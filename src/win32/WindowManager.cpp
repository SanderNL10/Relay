#include "win32/WindowManager.h"

#include <dwmapi.h>

#include <algorithm>
#include <cwctype>

namespace bp {
namespace {

struct UniqueHandle {
    HANDLE h = nullptr;
    UniqueHandle() = default;
    explicit UniqueHandle(HANDLE handle) : h(handle) {}
    ~UniqueHandle() {
        if (h != nullptr && h != INVALID_HANDLE_VALUE) {
            CloseHandle(h);
        }
    }
    UniqueHandle(const UniqueHandle&) = delete;
    UniqueHandle& operator=(const UniqueHandle&) = delete;
    [[nodiscard]] bool valid() const noexcept {
        return h != nullptr && h != INVALID_HANDLE_VALUE;
    }
};

std::wstring ReadWindowTextSafe(HWND hwnd) {
    if (hwnd == nullptr || !IsWindow(hwnd)) {
        return {};
    }
    const int len = GetWindowTextLengthW(hwnd);
    if (len <= 0) {
        return {};
    }
    std::wstring title(static_cast<size_t>(len) + 1, L'\0');
    const int copied = GetWindowTextW(hwnd, title.data(), len + 1);
    if (copied <= 0) {
        return {};
    }
    title.resize(static_cast<size_t>(copied));
    return title;
}

std::wstring ReadClassNameSafe(HWND hwnd) {
    if (hwnd == nullptr || !IsWindow(hwnd)) {
        return {};
    }
    wchar_t buf[256]{};
    const int copied = GetClassNameW(hwnd, buf, static_cast<int>(std::size(buf)));
    if (copied <= 0) {
        return {};
    }
    return std::wstring(buf, static_cast<size_t>(copied));
}

std::wstring ReadProcessExeName(uint32_t pid) {
    if (pid == 0) {
        return {};
    }
    UniqueHandle proc(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, static_cast<DWORD>(pid)));
    if (!proc.valid()) {
        return {};
    }
    std::wstring path(1024, L'\0');
    DWORD size = static_cast<DWORD>(path.size());
    if (!QueryFullProcessImageNameW(proc.h, 0, path.data(), &size) || size == 0) {
        return {};
    }
    path.resize(static_cast<size_t>(size));
    const size_t slash = path.find_last_of(L"\\/");
    if (slash != std::wstring::npos) {
        return path.substr(slash + 1);
    }
    return path;
}

bool IsBlankOrWhitespace(const std::wstring& s) {
    return std::all_of(s.begin(), s.end(), [](wchar_t ch) {
        return std::iswspace(ch) != 0;
    });
}

bool IsWindowCloaked(HWND hwnd) {
    DWORD cloaked = 0;
    const HRESULT hr = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked));
    return SUCCEEDED(hr) && cloaked != 0;
}

std::wstring ToLowerCopy(const std::wstring& s) {
    std::wstring out = s;
    std::transform(out.begin(), out.end(), out.begin(), [](wchar_t ch) {
        return static_cast<wchar_t>(std::towlower(ch));
    });
    return out;
}

bool EqualsIgnoreCase(const std::wstring& a, const std::wstring& b) {
    return _wcsicmp(a.c_str(), b.c_str()) == 0;
}

bool ContainsIgnoreCase(const std::wstring& haystack, const std::wstring& needle) {
    if (needle.empty()) {
        return true;
    }
    const std::wstring h = ToLowerCopy(haystack);
    const std::wstring n = ToLowerCopy(needle);
    return h.find(n) != std::wstring::npos;
}

struct EnumContext {
    HWND excludeHwnd = nullptr;
    std::vector<WindowInfo>* out = nullptr;
};

BOOL CALLBACK EnumWindowsProc(HWND hwnd, LPARAM lParam) {
    auto* ctx = reinterpret_cast<EnumContext*>(lParam);
    if (ctx == nullptr || ctx->out == nullptr) {
        return FALSE;
    }
    if (hwnd == ctx->excludeHwnd) {
        return TRUE;
    }
    if (!IsWindowVisible(hwnd)) {
        return TRUE;
    }

    const LONG_PTR exStyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if ((exStyle & WS_EX_TOOLWINDOW) != 0) {
        return TRUE;
    }

    if (IsWindowCloaked(hwnd)) {
        return TRUE;
    }

    std::wstring title = ReadWindowTextSafe(hwnd);
    if (title.empty() || IsBlankOrWhitespace(title)) {
        return TRUE;
    }

    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);

    WindowInfo info{};
    info.hwnd = static_cast<uint64_t>(reinterpret_cast<uintptr_t>(hwnd));
    info.pid = static_cast<uint32_t>(pid);
    info.title = std::move(title);
    info.className = ReadClassNameSafe(hwnd);
    info.processName = ReadProcessExeName(info.pid);
    info.isElevated = WindowManager::IsProcessElevated(info.pid);

    ctx->out->push_back(std::move(info));
    return TRUE;
}

} // namespace

std::vector<WindowInfo> WindowManager::EnumerateVisibleWindows(HWND excludeHwnd) {
    std::vector<WindowInfo> results;
    EnumContext ctx{ excludeHwnd, &results };
    EnumWindows(&EnumWindowsProc, reinterpret_cast<LPARAM>(&ctx));
    return results;
}

bool WindowManager::IsProcessElevated(uint32_t pid) {
    if (pid == 0) {
        return false;
    }
    UniqueHandle proc(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, static_cast<DWORD>(pid)));
    if (!proc.valid()) {
        return GetLastError() == ERROR_ACCESS_DENIED;
    }

    HANDLE rawToken = nullptr;
    if (!OpenProcessToken(proc.h, TOKEN_QUERY, &rawToken)) {
        return GetLastError() == ERROR_ACCESS_DENIED;
    }
    UniqueHandle token(rawToken);

    TOKEN_ELEVATION elevation{};
    DWORD returned = 0;
    if (!GetTokenInformation(token.h, TokenElevation, &elevation, sizeof(elevation), &returned)) {
        return false;
    }
    return elevation.TokenIsElevated != 0;
}

bool WindowManager::IsCurrentProcessElevated() {
    HANDLE rawToken = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &rawToken)) {
        return false;
    }
    UniqueHandle token(rawToken);

    TOKEN_ELEVATION elevation{};
    DWORD returned = 0;
    if (!GetTokenInformation(token.h, TokenElevation, &elevation, sizeof(elevation), &returned)) {
        return false;
    }
    return elevation.TokenIsElevated != 0;
}

bool WindowManager::IsTargetWindowFocusedAndActive(
    const SafetyConfig& safety,
    HWND* outMatchedHwnd,
    bool* outElevatedWarning) {
    if (outMatchedHwnd != nullptr) {
        *outMatchedHwnd = nullptr;
    }
    if (outElevatedWarning != nullptr) {
        *outElevatedWarning = false;
    }

    if (!safety.windowLockEnabled) {
        return true;
    }

    if (safety.lockedProcessName.empty() &&
        safety.lockedWindowTitle.empty() &&
        safety.lockedWindowClass.empty()) {
        return false;
    }

    HWND fg = GetForegroundWindow();
    if (fg == nullptr || !IsWindow(fg) || IsIconic(fg)) {
        return false;
    }

    DWORD pid = 0;
    GetWindowThreadProcessId(fg, &pid);
    const std::wstring procName = ReadProcessExeName(static_cast<uint32_t>(pid));
    const std::wstring clsName = ReadClassNameSafe(fg);
    const std::wstring title = ReadWindowTextSafe(fg);
    const bool targetElevated = IsProcessElevated(static_cast<uint32_t>(pid));

    if (!safety.lockedProcessName.empty()) {
        if (!procName.empty()) {
            if (!EqualsIgnoreCase(procName, safety.lockedProcessName)) {
                return false;
            }
        } else {
            // If OpenProcess failed due to elevation, allow title/class to identify target.
            if (!targetElevated ||
                (safety.lockedWindowTitle.empty() && safety.lockedWindowClass.empty())) {
                return false;
            }
        }
    }

    if (!safety.lockedWindowClass.empty()) {
        if (!EqualsIgnoreCase(clsName, safety.lockedWindowClass)) {
            return false;
        }
    }

    if (!safety.lockedWindowTitle.empty()) {
        if (!ContainsIgnoreCase(title, safety.lockedWindowTitle)) {
            return false;
        }
    }

    if (outMatchedHwnd != nullptr) {
        *outMatchedHwnd = fg;
    }
    if (outElevatedWarning != nullptr) {
        *outElevatedWarning = targetElevated && !IsCurrentProcessElevated();
    }
    return true;
}

std::wstring WindowManager::GetWindowTitleAtPoint(int32_t physX, int32_t physY) {
    const POINT pt{ static_cast<LONG>(physX), static_cast<LONG>(physY) };
    HWND hwnd = WindowFromPoint(pt);
    if (hwnd == nullptr) {
        return {};
    }

    HWND root = GetAncestor(hwnd, GA_ROOT);
    if (root != nullptr) {
        std::wstring rootTitle = ReadWindowTextSafe(root);
        if (!rootTitle.empty()) {
            return rootTitle;
        }
    }
    return ReadWindowTextSafe(hwnd);
}

} // namespace bp
