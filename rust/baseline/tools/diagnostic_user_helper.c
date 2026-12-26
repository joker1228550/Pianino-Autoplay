/* Real, isolated USER lifecycle and nested/interleaved return-correlation probe.
 * Build only this helper with the installed MSVC compiler.  The product is an
 * unchanged retained Portable.  No window enumeration, text reading or hooks.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static HANDLE entered[2], release_workers;
static DWORD worker_ids[2];
static ULONG_PTR worker_results[2];
static HMENU menus[2];
static BOOL menu_destroyed[2];

__declspec(dllexport) __declspec(noinline)
ULONG_PTR pn_user_inner(ULONG_PTR tag) {
    DWORD index = (DWORD)(tag - 1);
    menus[index] = CreatePopupMenu();
    if (menus[index] == NULL || !SetEvent(entered[index])) return 0;
    if (WaitForSingleObject(release_workers, 10000) != WAIT_OBJECT_0) return 0;
    menu_destroyed[index] = DestroyMenu(menus[index]);
    if (!menu_destroyed[index]) return 0;
    return tag + 100;
}

__declspec(dllexport) __declspec(noinline)
ULONG_PTR pn_user_outer(ULONG_PTR tag) {
    /* The volatile access after the call prevents tail-call folding. */
    volatile ULONG_PTR result = pn_user_inner(tag);
    return result ? result + 1000 : 0;
}

static DWORD WINAPI worker(void *argument) {
    ULONG_PTR tag = (ULONG_PTR)argument;
    DWORD index = (DWORD)(tag - 1);
    worker_ids[index] = GetCurrentThreadId();
    /* Both threads execute this same actual outer callsite. */
    worker_results[index] = pn_user_outer(tag);
    return worker_results[index] == tag + 1100 ? 0 : 1;
}

int main(void) {
    char command[16];
    HANDLE threads[2] = {NULL, NULL};
    DWORD exits[2] = {1, 1};
    BYTE mask[32] = {0}, pixels[16 * 16 * 4] = {0};
    ICONINFO icon_info;
    HBITMAP icon_mask = NULL, icon_color = NULL;
    HICON icon = NULL, shared_icon = NULL;
    HCURSOR cursor = NULL, shared_cursor = NULL;
    BOOL icon_destroyed = FALSE, cursor_destroyed = FALSE;
    BOOL caret_created = FALSE, caret_destroyed = FALSE;
    HWND own_window;
    int ok = 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    own_window = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPED,
        0, 0, 64, 64, NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (!own_window) return 2;
    entered[0] = CreateEventW(NULL, TRUE, FALSE, NULL);
    entered[1] = CreateEventW(NULL, TRUE, FALSE, NULL);
    release_workers = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!entered[0] || !entered[1] || !release_workers) return 3;
    printf("{\"schema\":\"pianino.user-helper.v1\",\"ready\":true,\"pid\":%lu}\n", GetCurrentProcessId());
    if (!fgets(command, sizeof(command), stdin) || strcmp(command, "run\n")) return 4;
    for (ULONG_PTR i = 0; i < 2; ++i) {
        threads[i] = CreateThread(NULL, 0, worker, (void *)(i + 1), 0, NULL);
        if (!threads[i]) return 5;
    }
    /* Both inner frames must be live before either is allowed to return. */
    if (WaitForMultipleObjects(2, entered, TRUE, 10000) != WAIT_OBJECT_0) return 6;
    if (!SetEvent(release_workers)) return 7;
    if (WaitForMultipleObjects(2, threads, TRUE, 10000) != WAIT_OBJECT_0) return 8;
    for (int i = 0; i < 2; ++i) {
        if (!GetExitCodeThread(threads[i], &exits[i])) return 9;
    }
    icon_mask = CreateBitmap(16, 16, 1, 1, mask);
    icon_color = CreateBitmap(16, 16, 1, 32, pixels);
    if (!icon_mask || !icon_color) return 10;
    ZeroMemory(&icon_info, sizeof(icon_info));
    icon_info.fIcon = TRUE;
    icon_info.hbmMask = icon_mask;
    icon_info.hbmColor = icon_color;
    icon = CreateIconIndirect(&icon_info);
    cursor = CreateCursor(GetModuleHandleW(NULL), 0, 0, 16, 16, mask, mask);
    shared_icon = LoadIconW(NULL, MAKEINTRESOURCEW(32512)); /* IDI_APPLICATION */
    shared_cursor = LoadCursorW(NULL, MAKEINTRESOURCEW(32512)); /* IDC_ARROW */
    if (icon) icon_destroyed = DestroyIcon(icon);
    if (cursor) cursor_destroyed = DestroyCursor(cursor);
    caret_created = CreateCaret(own_window, NULL, 2, 2);
    if (caret_created) caret_destroyed = DestroyCaret();
    DeleteObject(icon_mask);
    DeleteObject(icon_color);
    ok = exits[0] == 0 && exits[1] == 0 && icon && cursor && shared_icon && shared_cursor
        && icon_destroyed && cursor_destroyed && caret_created && caret_destroyed;
    printf("{\"ok\":%s,\"pid\":%lu,\"main_tid\":%lu,\"worker_tids\":[%lu,%lu],"
        "\"results\":[%llu,%llu],\"menus\":[%llu,%llu],\"menu_destroyed\":[%ld,%ld],"
        "\"icon\":%llu,\"cursor\":%llu,\"shared_icon\":%llu,\"shared_cursor\":%llu,"
        "\"icon_destroyed\":%ld,\"cursor_destroyed\":%ld,\"caret_created\":%ld,\"caret_destroyed\":%ld}\n",
        ok ? "true" : "false", GetCurrentProcessId(), GetCurrentThreadId(),
        worker_ids[0], worker_ids[1], (unsigned long long)worker_results[0], (unsigned long long)worker_results[1],
        (unsigned long long)(uintptr_t)menus[0], (unsigned long long)(uintptr_t)menus[1],
        (long)menu_destroyed[0], (long)menu_destroyed[1], (unsigned long long)(uintptr_t)icon,
        (unsigned long long)(uintptr_t)cursor, (unsigned long long)(uintptr_t)shared_icon,
        (unsigned long long)(uintptr_t)shared_cursor, (long)icon_destroyed, (long)cursor_destroyed,
        (long)caret_created, (long)caret_destroyed);
    if (!fgets(command, sizeof(command), stdin) || strcmp(command, "quit\n")) return 11;
    for (int i = 0; i < 2; ++i) {
        CloseHandle(threads[i]);
        CloseHandle(entered[i]);
    }
    CloseHandle(release_workers);
    if (!DestroyWindow(own_window)) return 12;
    printf("{\"bye\":true,\"pid\":%lu}\n", GetCurrentProcessId());
    return ok ? 0 : 13;
}
