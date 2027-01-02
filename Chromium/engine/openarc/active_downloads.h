// A DownloadManager numbers items within a profile. The shell cancels by number alone,
// so each live transfer needs a number unique across all the process's profiles.
#pragma once

#include <cstdint>
#include <map>
#include <optional>
#include <utility>

namespace openarc {

template <typename ItemPtr, typename Owner>
class ActiveDownloads {
 public:
  struct Transfer {
    uint32_t identifier;
    Owner owner;
  };

  template <typename Observer>
  bool Track(ItemPtr item, Owner owner, Observer* observer) {
    // WebKit and Ladybird use the upper two bits. Never recycle a stale cancel action.
    if (last_identifier_ == 0x3fffffffu || items_.contains(item)) {
      return false;
    }
    items_.emplace(item, Transfer{++last_identifier_, std::move(owner)});
    item->AddObserver(observer);
    return true;
  }

  template <typename Observer>
  void Forget(ItemPtr item, Observer* observer) {
    if (items_.erase(item)) {
      item->RemoveObserver(observer);
    }
  }

  // A shell callback can cancel the download synchronously. Detach a completed item
  // before dispatch and keep the owner alive until the callback returns.
  template <typename Observer>
  std::optional<Transfer> Snapshot(ItemPtr item, Observer* observer) {
    auto it = items_.find(item);
    if (it == items_.end()) {
      return std::nullopt;
    }
    Transfer transfer = it->second;
    if (item->IsDone()) {
      Forget(item, observer);
    }
    return transfer;
  }

  void Cancel(uint32_t identifier) {
    for (const auto& [item, transfer] : items_) {
      if (transfer.identifier == identifier) {
        item->Cancel(/*user_cancel=*/true);
        return;
      }
    }
  }

  // Lets a file Chromium holds be finished: one over plain http, one that could harm the computer, or both.
  void Accept(uint32_t identifier) {
    for (const auto& [key, transfer] : items_) {
      if (transfer.identifier == identifier) {
        // Chromium finishes a file that has arrived in the last of these calls, which takes the entry away.
        const ItemPtr item = key;
        if (item->IsInsecure()) {
          item->ValidateInsecureDownload();
        }
        if (items_.contains(item) && item->IsDangerous()) {
          item->ValidateDangerousDownload();
        }
        return;
      }
    }
  }

 private:
  uint32_t last_identifier_ = 0;
  std::map<ItemPtr, Transfer> items_;
};

}  // namespace openarc
