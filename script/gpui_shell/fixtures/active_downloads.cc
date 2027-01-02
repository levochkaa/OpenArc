// Two managers assign the same local number. The UI can only send one number back.
#include "openarc/active_downloads.h"

#include <cassert>

struct Item;
using Downloads = openarc::ActiveDownloads<Item*, unsigned>;

struct Item {
  unsigned manager_id = 7;
  Downloads* observer = nullptr;
  bool done = false;
  bool insecure = false;
  bool dangerous = false;
  int canceled = 0;
  int detached = 0;
  unsigned final_owner = 0;

  bool IsDone() const { return done; }
  bool IsInsecure() const { return insecure; }
  bool IsDangerous() const { return dangerous; }
  void ValidateInsecureDownload() {
    assert(insecure && observer);
    insecure = false;
    FinishUnlessHeld();
  }
  void ValidateDangerousDownload() {
    assert(dangerous && observer);
    dangerous = false;
    FinishUnlessHeld();
  }
  // Chromium finishes a file that has arrived before the last answer's call returns.
  void FinishUnlessHeld() {
    auto* watch = observer;
    done = !insecure && !dangerous;
    assert(watch->Snapshot(this, watch) && !observer == done);
  }
  void AddObserver(Downloads* watch) {
    assert(!observer);
    observer = watch;
  }
  void RemoveObserver(Downloads* watch) {
    assert(observer == watch);
    observer = nullptr;
    ++detached;
  }
  void Cancel(bool user_cancel) {
    assert(user_cancel && observer);
    ++canceled;
    done = true;
    // Chromium can report the final state before Cancel returns.
    auto* watch = observer;
    auto final = watch->Snapshot(this, watch);
    assert(final && !observer);
    final_owner = final->owner;
    watch->Cancel(final->identifier);
  }
};

int main() {
  Downloads downloads;
  Item first, second;
  assert(first.manager_id == second.manager_id);
  assert(downloads.Track(&first, 101, &downloads));
  assert(downloads.Track(&second, 202, &downloads));
  assert(!downloads.Track(&second, 303, &downloads));
  auto a = downloads.Snapshot(&first, &downloads);
  auto b = downloads.Snapshot(&second, &downloads);
  assert(a && b && a->identifier != b->identifier);
  assert(a->identifier && b->identifier && (a->identifier | b->identifier) < 0x40000000u);
  downloads.Cancel(b->identifier);
  assert(!first.canceled && second.canceled == 1 && second.final_owner == 202);
  assert(second.detached == 1 && !downloads.Snapshot(&second, &downloads));
  assert(downloads.Snapshot(&first, &downloads)->identifier == a->identifier);
  // Both the address and the manager number can be reused after destruction.
  second = Item{};
  assert(downloads.Track(&second, 303, &downloads));
  downloads.Cancel(b->identifier);
  assert(!second.canceled);
  downloads.Forget(&second, &downloads);
  assert(second.detached == 1);
  // Only the file asked about is let through, and only while Chromium holds it.
  Item plain;
  plain.insecure = true;
  assert(downloads.Track(&plain, 404, &downloads));
  auto held = downloads.Snapshot(&plain, &downloads);
  downloads.Accept(a->identifier);
  assert(plain.insecure && !first.done);
  downloads.Accept(held->identifier);
  assert(!plain.insecure && plain.detached == 1);
  downloads.Accept(held->identifier);
  // One answer covers a file held for both reasons, and one that could do harm alone.
  for (bool insecure : {true, false}) {
    Item harmful;
    harmful.insecure = insecure;
    harmful.dangerous = true;
    assert(downloads.Track(&harmful, 505, &downloads));
    downloads.Accept(downloads.Snapshot(&harmful, &downloads)->identifier);
    assert(!harmful.insecure && !harmful.dangerous && harmful.done && harmful.detached == 1);
  }
  first.done = true;
  auto completed = downloads.Snapshot(&first, &downloads);
  assert(completed && completed->owner == 101 && first.detached == 1);
  downloads.Cancel(a->identifier);
  assert(!first.canceled);
}
