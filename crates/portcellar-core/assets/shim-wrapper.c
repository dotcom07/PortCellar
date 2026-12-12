/*
 * PortCellar Shim wrapper (v2).
 *
 * Installed in place of a Windows executable whose original was renamed to
 * <name>_real.exe. Before starting the original, applies optional per-process:
 *   - SHIM_APPEND (command-line arguments unless SHIM_UNLESS matches)
 *   - SHIM_ENV (semicolon-separated KEY=VALUE environment overrides)
 *   - SHIM_DLL_OVERRIDES (prepended to WINEDLLOVERRIDES)
 *   - SHIM_DLL_DIR (extra DLL search directory via SetDllDirectoryW)
 *
 * Derived from the MIT-licensed steamwebhelper-wrapper in
 * ramiabih/play-windows-steam-on-mac.
 */

#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif

#include <windows.h>
#include <stdlib.h>
#include <wchar.h>

#if !defined(SHIM_MARKER)
#error SHIM_MARKER is required
#endif
#ifndef SHIM_APPEND
#define SHIM_APPEND L""
#endif
#ifndef SHIM_UNLESS
#define SHIM_UNLESS L""
#endif
#ifndef SHIM_ENV
#define SHIM_ENV L""
#endif
#ifndef SHIM_DLL_OVERRIDES
#define SHIM_DLL_OVERRIDES L""
#endif
#ifndef SHIM_DLL_DIR
#define SHIM_DLL_DIR L""
#endif

#if defined(__GNUC__)
__attribute__((used))
#endif
static const volatile char portcellar_shim_marker[] = SHIM_MARKER;

static wchar_t *resolve_real_binary(void)
{
    wchar_t self[MAX_PATH];
    DWORD len = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (len == 0 || len >= MAX_PATH - 8) return NULL;

    wchar_t *dot = wcsrchr(self, L'.');
    wchar_t *slash = wcsrchr(self, L'\\');
    if (!dot || !slash || dot < slash) return NULL;

    wchar_t *real = (wchar_t *)calloc(len + 8, sizeof(wchar_t));
    if (!real) return NULL;
    wcsncpy(real, self, (size_t)(dot - self));
    wcscat(real, L"_real");
    wcscat(real, dot);
    return real;
}

static const wchar_t *args_tail(void)
{
    const wchar_t *cmd = GetCommandLineW();
    if (!cmd) return L"";

    int in_quotes = 0;
    while (*cmd) {
        wchar_t c = *cmd;
        if (c == L'"') in_quotes = !in_quotes;
        else if (c == L' ' && !in_quotes) break;
        ++cmd;
    }
    while (*cmd == L' ') ++cmd;
    return cmd;
}

static void apply_env_pairs(const wchar_t *pairs)
{
    if (!pairs || !*pairs) return;
    size_t len = wcslen(pairs);
    wchar_t *buf = (wchar_t *)calloc(len + 1, sizeof(wchar_t));
    if (!buf) return;
    wcscpy(buf, pairs);

    wchar_t *cursor = buf;
    while (*cursor) {
        wchar_t *sep = wcschr(cursor, L'\n');
        if (sep) *sep = L'\0';
        wchar_t *eq = wcschr(cursor, L'=');
        if (eq && eq > cursor) {
            *eq = L'\0';
            SetEnvironmentVariableW(cursor, eq + 1);
        }
        if (!sep) break;
        cursor = sep + 1;
    }
    free(buf);
}

static void prepend_dll_overrides(const wchar_t *prefix)
{
    if (!prefix || !*prefix) return;
    DWORD existing_len = GetEnvironmentVariableW(L"WINEDLLOVERRIDES", NULL, 0);
    size_t cap = wcslen(prefix) + existing_len + 4;
    wchar_t *combined = (wchar_t *)calloc(cap, sizeof(wchar_t));
    if (!combined) return;
    wcscpy(combined, prefix);
    if (existing_len > 1) {
        wcscat(combined, L";");
        GetEnvironmentVariableW(
            L"WINEDLLOVERRIDES",
            combined + wcslen(combined),
            existing_len
        );
    }
    SetEnvironmentVariableW(L"WINEDLLOVERRIDES", combined);
    free(combined);
}

int wmain(void)
{
    wchar_t *real = resolve_real_binary();
    if (!real) return 1;

    const wchar_t *tail = args_tail();
    const wchar_t *unless = SHIM_UNLESS;
    int matched = !(*unless && wcsstr(tail, unless));

    if (matched) {
        apply_env_pairs(SHIM_ENV);
        prepend_dll_overrides(SHIM_DLL_OVERRIDES);
        if (SHIM_DLL_DIR[0] != L'\0') {
            SetDllDirectoryW(SHIM_DLL_DIR);
        }
    }

    const wchar_t *append = matched ? SHIM_APPEND : L"";
    size_t cap = wcslen(real) + wcslen(tail) + wcslen(append) + 8;
    wchar_t *cmdline = (wchar_t *)calloc(cap, sizeof(wchar_t));
    if (!cmdline) {
        free(real);
        return 1;
    }
    _snwprintf(cmdline, cap, L"\"%ls\" %ls%ls", real, tail, append);

    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    ZeroMemory(&pi, sizeof(pi));

    if (!CreateProcessW(real, cmdline, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        free(cmdline);
        free(real);
        return 1;
    }

    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    free(cmdline);
    free(real);
    return (int)code;
}
