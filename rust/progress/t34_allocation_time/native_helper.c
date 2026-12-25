/* Owned calibration only. No Pianino input, window, model, audio or game. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef LONG (NTAPI *create_fn)(PHANDLE, ACCESS_MASK, void *, ULONG, BOOLEAN);
typedef LONG (NTAPI *close_fn)(HANDLE);
typedef LONG (NTAPI *duplicate_fn)(HANDLE, HANDLE, HANDLE, PHANDLE, ACCESS_MASK, ULONG, ULONG);
static create_fn native_create;
static close_fn native_close;
static duplicate_fn native_duplicate;
static HANDLE work, done, ready;
static volatile LONG stop_worker;
static DWORD foreign_tid;
static LONG foreign_status;
static uintptr_t foreign_handle;

__declspec(noinline) static LONG deep_create(unsigned depth, PHANDLE out, ULONG event_type) {
    volatile LONG status;
    if (depth == 0) return native_create(out, 0x001f0003, NULL, event_type, FALSE);
    status = deep_create(depth - 1, out, event_type);
    return status;
}

static DWORD WINAPI foreign(void *context) {
    (void)context;
    foreign_tid = GetCurrentThreadId();
    if (!SetEvent(ready)) return 10;
    for (;;) {
        HANDLE event = NULL;
        /* The Job owns the hard deadline. CDB may pause all fixture threads
           while the observer reads a stack and arms its hardware return. */
        if (WaitForSingleObject(work, 605000) != WAIT_OBJECT_0) return 11;
        if (stop_worker) return 0;
        foreign_status = deep_create(20, &event, 1);
        foreign_handle = (uintptr_t)event;
        if (foreign_status >= 0 && native_close(event) < 0) return 12;
        if (!SetEvent(done)) return 13;
    }
}

static int bind_functions(void) {
    HMODULE module = GetModuleHandleW(L"ntdll.dll");
    FARPROC create = GetProcAddress(module, "NtCreateEvent");
    FARPROC close = GetProcAddress(module, "NtClose");
    FARPROC duplicate = GetProcAddress(module, "NtDuplicateObject");
    C_ASSERT(sizeof(create_fn) == sizeof(FARPROC));
    C_ASSERT(sizeof(close_fn) == sizeof(FARPROC));
    C_ASSERT(sizeof(duplicate_fn) == sizeof(FARPROC));
    if (!create || !close || !duplicate) return 0;
    memcpy(&native_create, &create, sizeof(create));
    memcpy(&native_close, &close, sizeof(close));
    memcpy(&native_duplicate, &duplicate, sizeof(duplicate));
    return 1;
}

int main(void) {
    HANDLE primary = NULL, alias = NULL, thread = NULL;
    unsigned ordinal;
    int result = 1;
    char command[64];
    if (!bind_functions()) return 20;
    work = CreateEventW(NULL, FALSE, FALSE, NULL);
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!work || !done || !ready) goto cleanup;
    thread = CreateThread(NULL, 0, foreign, NULL, 0, NULL);
    if (!thread || WaitForSingleObject(ready, 5000) != WAIT_OBJECT_0) goto cleanup;
    printf("{\"ready\":true,\"pid\":%lu,\"tid\":%lu,\"foreign_tid\":%lu}\n",
           GetCurrentProcessId(), GetCurrentThreadId(), foreign_tid);
    fflush(stdout);
    for (ordinal = 1; ordinal <= 64; ordinal++) {
        LONG status = 0;
        uintptr_t observed = 0;
        DWORD tid = GetCurrentThreadId();
        if (!fgets(command, sizeof(command), stdin)) goto cleanup;
        if (!strchr(command, '\n')) goto cleanup;
        command[strcspn(command, "\r\n")] = 0;
        if (!strcmp(command, "foreign")) {
            if (!SetEvent(work) || WaitForSingleObject(done, 15000) != WAIT_OBJECT_0) goto cleanup;
            status = foreign_status;
            observed = foreign_handle;
            tid = foreign_tid;
        } else if (!strcmp(command, "create") && !primary) {
            status = deep_create(20, &primary, 1);
            observed = (uintptr_t)primary;
        } else if (!strcmp(command, "create_fail") && !primary) {
            status = deep_create(20, &primary, 2); /* invalid EVENT_TYPE */
            observed = (uintptr_t)primary;
            if (status >= 0 || primary) goto cleanup;
        } else if (!strcmp(command, "duplicate") && primary && !alias) {
            status = native_duplicate(GetCurrentProcess(), primary, GetCurrentProcess(), &alias, 0, 0, 2);
            observed = (uintptr_t)alias;
        } else if (!strcmp(command, "close_source") && primary && !alias) {
            status = native_duplicate(GetCurrentProcess(), primary, GetCurrentProcess(), &alias, 0, 0, 3);
            observed = (uintptr_t)alias;
            if (status >= 0) primary = NULL;
        } else if (!strcmp(command, "close") && primary) {
            observed = (uintptr_t)primary;
            status = native_close(primary);
            if (status >= 0) primary = NULL;
        } else if (!strcmp(command, "close_duplicate") && alias) {
            observed = (uintptr_t)alias;
            status = native_close(alias);
            if (status >= 0) alias = NULL;
        } else if (!strcmp(command, "quit") && !primary && !alias) {
            printf("{\"ok\":true,\"ordinal\":%u,\"quit\":true}\n", ordinal);
            fflush(stdout);
            result = 0;
            goto cleanup;
        } else goto cleanup;
        printf("{\"ok\":true,\"ordinal\":%u,\"op\":\"%s\",\"tid\":%lu,\"status\":%lu,\"handle\":%llu}\n",
               ordinal, command, tid, (unsigned long)(ULONG)status, (unsigned long long)observed);
        fflush(stdout);
    }
cleanup:
    if (primary) native_close(primary);
    if (alias) native_close(alias);
    stop_worker = 1;
    if (work) SetEvent(work);
    if (thread) {
        if (WaitForSingleObject(thread, 5000) != WAIT_OBJECT_0) result = 2;
        CloseHandle(thread);
    }
    if (ready) CloseHandle(ready);
    if (done) CloseHandle(done);
    if (work) CloseHandle(work);
    return result;
}
