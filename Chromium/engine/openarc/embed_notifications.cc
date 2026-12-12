// Sites' notifications on Windows and Linux; see embed_notifications.h.

#include "openarc/embed_notifications.h"

#include <stddef.h>

#include <algorithm>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <utility>

#include "base/compiler_specific.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/ref_counted_memory.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/notifications/notification_common.h"
#include "chrome/browser/notifications/notification_display_service_impl.h"
#include "chrome/browser/notifications/notification_handler.h"
#include "chrome/browser/notifications/notification_platform_bridge.h"
#include "chrome/browser/notifications/notification_platform_bridge_message_center.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/notifications/notification_operation.h"
#include "openarc/embed_page.h"
#include "ui/base/models/image_model.h"
#include "ui/gfx/image/image.h"
#include "ui/message_center/public/cpp/notification.h"
#include "url/gurl.h"

namespace openarc::embed {

namespace {

oa_chrome_more_events g_more_events = {};

// A member of the shell's table, or null where its table (from an older shell) ends before it.
template <typename Member>
Member MoreEvent(Member oa_chrome_more_events::* member, size_t end_of_member) {
  return g_more_events.size >= end_of_member ? g_more_events.*member : nullptr;
}
#define OA_MORE_EVENT(name) \
  MoreEvent(&oa_chrome_more_events::name, offsetof(oa_chrome_more_events, name) + sizeof(g_more_events.name))

// The shell's functions live in its library, outside Chrome, so control-flow integrity's indirect-call check would
// stop calls to them.
template <typename Function, typename... Arguments>
DISABLE_CFI_ICALL void NotifyShell(Function function, Arguments... arguments) {
  if (function) {
    function(g_more_events.context, arguments...);
  }
}

bool IsWebNotification(NotificationHandler::Type type) {
  return type == NotificationHandler::Type::WEB_PERSISTENT || type == NotificationHandler::Type::WEB_NON_PERSISTENT;
}

// Hands sites' notifications to the shell, and the rest (and every one while no shell takes them) to Chrome's
// message center, as Chrome does where the system has no notifications of its own.
class ShellNotificationBridge : public NotificationPlatformBridge {
 public:
  struct Shown {
    std::string id;
    NotificationHandler::Type type;
    GURL origin;
    base::WeakPtr<Profile> profile;
  };

  void Display(NotificationHandler::Type type,
               Profile* profile,
               const message_center::Notification& notification,
               std::unique_ptr<NotificationCommon::Metadata> metadata) override {
    auto shown_event = OA_MORE_EVENT(notification_shown);
    if (!shown_event || !IsWebNotification(type)) {
      MessageCenter()->Display(type, profile, notification, std::move(metadata));
      return;
    }
    uint64_t number = NumberFor(profile, notification.id());
    shown_[number] = Shown{notification.id(), type, notification.origin_url(), profile->GetWeakPtr()};

    GURL document_url;
    if (const auto* page_metadata = NonPersistentNotificationMetadata::From(metadata.get())) {
      document_url = page_metadata->document_url;
    }
    oa_chrome_page_id page = NotificationPage(profile, document_url, notification.origin_url());

    scoped_refptr<base::RefCountedMemory> icon;
    const ui::ImageModel icon_model = notification.icon();
    if (icon_model.IsImage() && !icon_model.GetImage().IsEmpty()) {
      icon = icon_model.GetImage().As1xPNGBytes();
    }
    std::string buttons;
    for (const message_center::ButtonInfo& button : notification.buttons()) {
      if (!buttons.empty()) {
        buttons += '\n';
      }
      buttons += base::UTF16ToUTF8(button.title);
    }
    const std::string title = base::UTF16ToUTF8(notification.title());
    const std::string body = base::UTF16ToUTF8(notification.message());
    NotifyShell(shown_event, number, page, notification.origin_url().spec().c_str(), title.c_str(), body.c_str(),
                icon && icon->size() ? icon->data() : nullptr, icon ? icon->size() : 0, buttons.c_str(),
                notification.silent());
  }

  void Close(Profile* profile, const std::string& notification_id) override {
    auto it = numbers_.find({profile, notification_id});
    if (it == numbers_.end()) {
      MessageCenter()->Close(profile, notification_id);
      return;
    }
    uint64_t number = it->second;
    numbers_.erase(it);
    if (shown_.erase(number)) {
      NotifyShell(OA_MORE_EVENT(notification_closed), number);
    }
  }

  void GetDisplayed(Profile* profile, GetDisplayedNotificationsCallback callback) const override {
    MessageCenter()->GetDisplayed(
        profile, base::BindOnce(
                     [](std::set<std::string> own, GetDisplayedNotificationsCallback callback,
                        std::set<std::string> ids, bool supports_synchronization) {
                       ids.insert(own.begin(), own.end());
                       std::move(callback).Run(std::move(ids), supports_synchronization);
                     },
                     DisplayedOf(profile, nullptr), std::move(callback)));
  }

  void GetDisplayedForOrigin(Profile* profile,
                             const GURL& origin,
                             GetDisplayedNotificationsCallback callback) const override {
    MessageCenter()->GetDisplayedForOrigin(
        profile, origin,
        base::BindOnce(
            [](std::set<std::string> own, GetDisplayedNotificationsCallback callback, std::set<std::string> ids,
               bool supports_synchronization) {
              ids.insert(own.begin(), own.end());
              std::move(callback).Run(std::move(ids), supports_synchronization);
            },
            DisplayedOf(profile, &origin), std::move(callback)));
  }

  void SetReadyCallback(NotificationBridgeReadyCallback callback) override { std::move(callback).Run(true); }

  void DisplayServiceShutDown(Profile* profile) override {
    MessageCenter()->DisplayServiceShutDown(profile);
    for (auto it = numbers_.begin(); it != numbers_.end();) {
      if (it->first.first == profile || !profile) {
        if (shown_.erase(it->second)) {
          NotifyShell(OA_MORE_EVENT(notification_closed), it->second);
        }
        it = numbers_.erase(it);
      } else {
        ++it;
      }
    }
  }

  // The person acted on the notification the shell posted.
  void Operate(uint64_t number, NotificationOperation operation, std::optional<int> button, bool by_user) {
    auto it = shown_.find(number);
    if (it == shown_.end()) {
      return;
    }
    Shown shown = it->second;
    if (operation == NotificationOperation::kClose) {
      shown_.erase(it);
      std::erase_if(numbers_, [number](const auto& entry) { return entry.second == number; });
    }
    if (!shown.profile) {
      return;
    }
    NotificationDisplayServiceImpl::ProfileLoadedCallback(
        operation, shown.type, shown.origin, shown.id, button, /*reply=*/std::nullopt,
        operation == NotificationOperation::kClose ? std::optional<bool>(by_user) : std::nullopt,
        /*is_suspicious=*/std::nullopt, base::DoNothing(), shown.profile.get());
  }

 private:
  static NotificationPlatformBridge* MessageCenter() { return NotificationPlatformBridgeMessageCenter::Get(); }

  // Chrome's ids are per profile; the shell gets one number per profile and id, so a notification shown again with
  // the same id (the same tag) replaces the one before.
  uint64_t NumberFor(Profile* profile, const std::string& id) {
    auto [it, added] = numbers_.try_emplace({profile, id}, next_number_);
    if (added) {
      ++next_number_;
    }
    return it->second;
  }

  std::set<std::string> DisplayedOf(Profile* profile, const GURL* origin) const {
    std::set<std::string> ids;
    for (const auto& [number, shown] : shown_) {
      if (shown.profile.get() == profile && (!origin || shown.origin == *origin)) {
        ids.insert(shown.id);
      }
    }
    return ids;
  }

  std::map<std::pair<Profile*, std::string>, uint64_t> numbers_;
  std::map<uint64_t, Shown> shown_;
  uint64_t next_number_ = 1;
};

ShellNotificationBridge& Bridge() {
  static base::NoDestructor<ShellNotificationBridge> bridge;
  return *bridge;
}

}  // namespace

void InstallNotificationBridge() {
  g_notification_bridge = &Bridge();
}

const oa_chrome_more_events& MoreEvents() {
  return g_more_events;
}

namespace {

void CopyMoreEvents(const oa_chrome_more_events* events, size_t limit) {
  g_more_events = {};
  if (events) {
    const size_t size = std::min(events->size, limit);
    std::copy_n(reinterpret_cast<const uint8_t*>(events), size,
                reinterpret_cast<uint8_t*>(&g_more_events));
    g_more_events.size = size;
  }
}

}  // namespace

void SetMoreEvents(const oa_chrome_more_events* events) {
  CopyMoreEvents(events, sizeof(g_more_events));
}

void SetLegacyMoreEvents(const oa_chrome_more_events* events) {
  CopyMoreEvents(events, offsetof(oa_chrome_more_events, security_changed));
}

void ClickNotification(uint64_t notification, int button) {
  Bridge().Operate(notification, NotificationOperation::kClick,
                   button >= 0 ? std::optional<int>(button) : std::nullopt, false);
}

void CloseNotification(uint64_t notification, bool by_user) {
  Bridge().Operate(notification, NotificationOperation::kClose, std::nullopt, by_user);
}

bool ReportPageActivate(oa_chrome_page_id page) {
  auto activate = OA_MORE_EVENT(page_activate);
  if (!activate) {
    return false;
  }
  NotifyShell(activate, page);
  return true;
}

void ReportSecurityChanged(oa_chrome_page_id page, const char* url, int level) {
  NotifyShell(OA_MORE_EVENT(security_changed), page, url, level);
}

bool ReportDevToolsWillShow(oa_chrome_page_id page, uint64_t window) {
  auto will_show = OA_MORE_EVENT(devtools_will_show);
  if (!will_show) {
    return false;
  }
  NotifyShell(will_show, page, window);
  return true;
}

}  // namespace openarc::embed
