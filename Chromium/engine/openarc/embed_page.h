// OpenArc's pages on Windows and Linux (openarc_embed.h): Chrome's WebContents, held as tabs of a hidden Chrome
// Browser per profile so Chrome's tab helpers attach (extensions, passwords, permissions, find), each shown in a
// views widget that is a child window of the GPUI shell's page holder, the way CEF hosts a windowed browser (CEF's
// views_widget patch lets a widget take a native parent).
#ifndef OPENARC_EMBED_PAGE_H_
#define OPENARC_EMBED_PAGE_H_

#include "openarc/openarc_embed.h"

class GURL;
class Profile;

namespace content {
class WebContents;
}

namespace openarc::embed {

// The profile new pages open in, set once the browser has started.
void SetProfile(Profile* profile);
// Load a requested profile even before its first page opens. Only an omitted path means the default profile.
Profile* ProfileAt(const char* profile_path);
// The page's number when `contents` is one of OpenArc's pages, else 0.
oa_chrome_page_id PageIdOf(const content::WebContents* contents);
// The contents of one of OpenArc's pages, or null.
content::WebContents* ContentsOf(oa_chrome_page_id page);

// The page in use in a profile: its hidden browser's active tab, when that is one of OpenArc's pages.
content::WebContents* PageInUse(Profile* profile);
// The page of `profile` showing `document_url`, else one on the site of `origin`; 0 when none is open.
oa_chrome_page_id NotificationPage(Profile* profile, const GURL& document_url, const GURL& origin);

void ReportCapture(content::WebContents* contents);
void SetEvents(const oa_chrome_events* events);
void ReserveKey(int windows_key_code, uint32_t modifiers, uint32_t id);
void ClearReservedKeys();
oa_chrome_page_id CreatePage(uint64_t parent, int width, int height, const char* url, bool hidden);
void LoadPage(oa_chrome_page_id page, const char* url);
void CommandPage(oa_chrome_page_id page, int command);
void SetClipboardSink(void (*sink)(const char*));
void PageScale(oa_chrome_page_id page, float scale);
void PageFrame(oa_chrome_page_id page, void (*done)(void*, const uint8_t*, int, int, int), void* context);
uint64_t PageFrameSerial(oa_chrome_page_id page);
void PageSetOccluded(oa_chrome_page_id page, bool occluded);
void PageInput(oa_chrome_page_id page, int kind, float x, float y, float dx, float dy, int button,
               int clicks, int modifiers, int key_code, const char* text);
void SetPageHidden(oa_chrome_page_id page, bool hidden);
void SetPageFocus(oa_chrome_page_id page, bool focus);
void SetPageBounds(oa_chrome_page_id page, int x, int y, int width, int height);
void SetPageFrame(oa_chrome_page_id page, int x, int y, int width, int height);
bool AttachPage(oa_chrome_page_id page, uint64_t parent, int width, int height, bool hidden);
void FindInPage(oa_chrome_page_id page, const char* text, bool forward, bool find_next);
void StopFindingInPage(oa_chrome_page_id page);
void SetPageMuted(oa_chrome_page_id page, bool muted);
// 1 allows, 0 blocks, -1 closes the prompt without an answer.
void AnswerPermission(uint64_t prompt, int answer);
void CancelDownload(uint32_t download);
void AcceptInsecureDownload(uint32_t download);
void SetDownloadDirectory(const char* path);
void FillPassword(oa_chrome_page_id page,
                  const char* frame,
                  const char* url_prefix,
                  const char* username,
                  const char* password);
void ClosePage(oa_chrome_page_id page);
// Version 7 (openarc_embed.h).
int64_t RendererProcessID(oa_chrome_page_id page);
void ExitPageFullscreen(oa_chrome_page_id page);
void ControlMedia(oa_chrome_page_id page, const char* action);
void SetMediaVolume(oa_chrome_page_id page, double volume);
void SetPictureInPicture(oa_chrome_page_id page, bool active);
void EvaluateInPage(oa_chrome_page_id page,
                    const char* script,
                    void (*done)(void* context, const char* result),
                    void* context);
void ContextCommand(oa_chrome_page_id page, const char* command, const char* argument, int x, int y);
void DownloadPageImage(oa_chrome_page_id page,
                       const char* address,
                       void (*done)(void*, const uint8_t*, size_t),
                       void* context);
bool SavePage(oa_chrome_page_id page, const char* path, int format);
double ZoomLevel(oa_chrome_page_id page);
void SetZoomLevel(oa_chrome_page_id page, double level);
int PageContentSetting(oa_chrome_page_id page, const char* url, const char* kind);
void SetPageContentSetting(oa_chrome_page_id page, const char* url, const char* kind, int value);
void AnswerDialog(uint64_t dialog, bool accept, const char* text);
// Version 8.
void AnswerLogin(uint64_t dialog, const char* username, const char* password);
void PrintPage(oa_chrome_page_id page);
oa_chrome_page_id CreatePageInProfile(uint64_t parent,
                                      int width,
                                      int height,
                                      const char* url,
                                      bool hidden,
                                      const char* profile_path,
                                      bool off_the_record);
void PageDevTools(oa_chrome_page_id page,
                  const char* method,
                  const char* params_json,
                  void (*done)(void* context, const char* result_json),
                  void* context);
// Closes every page and reports all_pages_closed; `done` runs after it.
void CloseAllPages(void (*done)());

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_PAGE_H_
