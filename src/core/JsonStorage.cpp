#include "core/JsonStorage.h"

#include <windows.h>
#include <shlobj.h>

#include <algorithm>
#include <array>
#include <charconv>
#include <cmath>
#include <cstdint>
#include <cwctype>
#include <filesystem>
#include <fstream>
#include <limits>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>
#include <variant>
#include <vector>

namespace bp {
namespace {

namespace fs = std::filesystem;

std::mutex& DataRootMutex() {
    static std::mutex m;
    return m;
}

std::wstring& CustomDataRoot() {
    static std::wstring path;
    return path;
}

std::string WideToUtf8(std::wstring_view wstr) {
    if (wstr.empty()) {
        return {};
    }
    const int size = WideCharToMultiByte(
        CP_UTF8, 0, wstr.data(), static_cast<int>(wstr.size()),
        nullptr, 0, nullptr, nullptr);
    if (size <= 0) {
        return {};
    }
    std::string out(static_cast<size_t>(size), '\0');
    WideCharToMultiByte(
        CP_UTF8, 0, wstr.data(), static_cast<int>(wstr.size()),
        out.data(), size, nullptr, nullptr);
    return out;
}

std::wstring Utf8ToWide(std::string_view str) {
    if (str.empty()) {
        return {};
    }
    const int size = MultiByteToWideChar(
        CP_UTF8, 0, str.data(), static_cast<int>(str.size()),
        nullptr, 0);
    if (size <= 0) {
        return {};
    }
    std::wstring out(static_cast<size_t>(size), L'\0');
    MultiByteToWideChar(
        CP_UTF8, 0, str.data(), static_cast<int>(str.size()),
        out.data(), size);
    return out;
}

bool IsReservedWindowsName(std::wstring_view stem) {
    std::wstring upper;
    upper.reserve(stem.size());
    for (wchar_t ch : stem) {
        if (ch >= L'a' && ch <= L'z') {
            upper.push_back(static_cast<wchar_t>(ch - L'a' + L'A'));
        } else {
            upper.push_back(ch);
        }
    }

    static constexpr std::array<std::wstring_view, 22> kReserved = {
        L"CON", L"PRN", L"AUX", L"NUL",
        L"COM1", L"COM2", L"COM3", L"COM4", L"COM5", L"COM6", L"COM7", L"COM8", L"COM9",
        L"LPT1", L"LPT2", L"LPT3", L"LPT4", L"LPT5", L"LPT6", L"LPT7", L"LPT8", L"LPT9"
    };
    for (std::wstring_view r : kReserved) {
        if (upper == r) {
            return true;
        }
    }
    return false;
}

std::optional<std::wstring> SanitizeName(std::wstring_view rawName) {
    size_t start = 0;
    size_t end = rawName.size();
    while (start < end && std::iswspace(rawName[start])) {
        ++start;
    }
    while (end > start && std::iswspace(rawName[end - 1])) {
        --end;
    }
    if (start >= end) {
        return std::nullopt;
    }

    std::wstring sanitized;
    sanitized.reserve(end - start);
    for (size_t i = start; i < end; ++i) {
        const wchar_t ch = rawName[i];
        const bool isIllegal = (ch < 0x20) ||
            ch == L'<' || ch == L'>' || ch == L':' || ch == L'"' ||
            ch == L'/' || ch == L'\\' || ch == L'|' || ch == L'?' || ch == L'*';
        sanitized.push_back(isIllegal ? L'_' : ch);
    }

    while (!sanitized.empty() && (sanitized.back() == L' ' || sanitized.back() == L'.')) {
        sanitized.pop_back();
    }
    if (sanitized.empty() || sanitized == L"." || sanitized == L"..") {
        return std::nullopt;
    }

    constexpr size_t kMaxNameLen = 120;
    if (sanitized.size() > kMaxNameLen) {
        sanitized.resize(kMaxNameLen);
        while (!sanitized.empty() && (sanitized.back() == L' ' || sanitized.back() == L'.')) {
            sanitized.pop_back();
        }
        if (sanitized.empty()) {
            return std::nullopt;
        }
    }

    const size_t dotPos = sanitized.find(L'.');
    const std::wstring_view stemPrefix = dotPos == std::wstring::npos
        ? std::wstring_view(sanitized)
        : std::wstring_view(sanitized).substr(0, dotPos);
    if (IsReservedWindowsName(stemPrefix)) {
        sanitized.insert(sanitized.begin(), L'_');
    }

    return sanitized;
}

// ============================================================================
// Self-contained UTF-8 JSON DOM, Parser, and Serializer
// ============================================================================

struct JsonValue;
using JsonArray = std::vector<JsonValue>;
using JsonObject = std::vector<std::pair<std::string, JsonValue>>;

struct JsonValue {
    using Storage = std::variant<
        std::nullptr_t,
        bool,
        int64_t,
        double,
        std::string,
        JsonArray,
        JsonObject>;

    Storage data{ nullptr };

    JsonValue() = default;
    JsonValue(std::nullptr_t) : data(nullptr) {}
    JsonValue(bool b) : data(b) {}
    JsonValue(int32_t i) : data(static_cast<int64_t>(i)) {}
    JsonValue(uint32_t u) : data(static_cast<int64_t>(u)) {}
    JsonValue(int64_t i) : data(i) {}
    JsonValue(double d) : data(std::isfinite(d) ? d : 0.0) {}
    JsonValue(std::string s) : data(std::move(s)) {}
    JsonValue(const char* s) : data(std::string(s ? s : "")) {}
    JsonValue(JsonArray a) : data(std::move(a)) {}
    JsonValue(JsonObject o) : data(std::move(o)) {}

    bool IsObject() const { return std::holds_alternative<JsonObject>(data); }
    bool IsArray() const { return std::holds_alternative<JsonArray>(data); }
    bool IsBool() const { return std::holds_alternative<bool>(data); }
    bool IsString() const { return std::holds_alternative<std::string>(data); }
    bool IsInt() const { return std::holds_alternative<int64_t>(data); }
    bool IsDouble() const { return std::holds_alternative<double>(data); }

    const JsonObject* AsObject() const { return std::get_if<JsonObject>(&data); }
    const JsonArray* AsArray() const { return std::get_if<JsonArray>(&data); }
};

void SetField(JsonObject& obj, std::string_view key, JsonValue val) {
    for (auto& kv : obj) {
        if (kv.first == key) {
            kv.second = std::move(val);
            return;
        }
    }
    obj.emplace_back(std::string(key), std::move(val));
}

const JsonValue* FindField(const JsonObject& obj, std::string_view key) {
    for (auto it = obj.rbegin(); it != obj.rend(); ++it) {
        if (it->first == key) {
            return &it->second;
        }
    }
    return nullptr;
}

class JsonParser {
public:
    explicit JsonParser(std::string_view src) : m_src(src) {
        if (m_src.size() >= 3 &&
            static_cast<unsigned char>(m_src[0]) == 0xEF &&
            static_cast<unsigned char>(m_src[1]) == 0xBB &&
            static_cast<unsigned char>(m_src[2]) == 0xBF) {
            m_pos = 3;
        }
    }

    bool Parse(JsonValue& out) {
        SkipWhitespace();
        if (!ParseValue(out, 0)) {
            return false;
        }
        SkipWhitespace();
        return m_pos == m_src.size();
    }

private:
    static constexpr int kMaxDepth = 128;

    void SkipWhitespace() {
        while (m_pos < m_src.size()) {
            const char c = m_src[m_pos];
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') {
                ++m_pos;
            } else {
                break;
            }
        }
    }

    bool ParseValue(JsonValue& out, int depth) {
        if (depth > kMaxDepth || m_pos >= m_src.size()) {
            return false;
        }

        const char c = m_src[m_pos];
        if (c == '{') {
            return ParseObject(out, depth + 1);
        }
        if (c == '[') {
            return ParseArray(out, depth + 1);
        }
        if (c == '"') {
            std::string s;
            if (!ParseString(s)) {
                return false;
            }
            out = JsonValue(std::move(s));
            return true;
        }
        if (c == 't') {
            if (m_src.substr(m_pos, 4) == "true") {
                m_pos += 4;
                out = JsonValue(true);
                return true;
            }
            return false;
        }
        if (c == 'f') {
            if (m_src.substr(m_pos, 5) == "false") {
                m_pos += 5;
                out = JsonValue(false);
                return true;
            }
            return false;
        }
        if (c == 'n') {
            if (m_src.substr(m_pos, 4) == "null") {
                m_pos += 4;
                out = JsonValue(nullptr);
                return true;
            }
            return false;
        }
        if (c == '-' || (c >= '0' && c <= '9')) {
            return ParseNumber(out);
        }
        return false;
    }

    bool ParseHex4(uint32_t& outCode) {
        if (m_pos + 4 > m_src.size()) {
            return false;
        }
        uint32_t val = 0;
        for (int i = 0; i < 4; ++i) {
            const char c = m_src[m_pos++];
            val <<= 4;
            if (c >= '0' && c <= '9') {
                val |= static_cast<uint32_t>(c - '0');
            } else if (c >= 'a' && c <= 'f') {
                val |= static_cast<uint32_t>(c - 'a' + 10);
            } else if (c >= 'A' && c <= 'F') {
                val |= static_cast<uint32_t>(c - 'A' + 10);
            } else {
                return false;
            }
        }
        outCode = val;
        return true;
    }

    static void AppendCodepointUtf8(uint32_t cp, std::string& out) {
        if (cp <= 0x7F) {
            out.push_back(static_cast<char>(cp));
        } else if (cp <= 0x7FF) {
            out.push_back(static_cast<char>(0xC0 | ((cp >> 6) & 0x1F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        } else if (cp <= 0xFFFF) {
            out.push_back(static_cast<char>(0xE0 | ((cp >> 12) & 0x0F)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        } else if (cp <= 0x10FFFF) {
            out.push_back(static_cast<char>(0xF0 | ((cp >> 18) & 0x07)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
        }
    }

    bool ParseString(std::string& out) {
        if (m_pos >= m_src.size() || m_src[m_pos] != '"') {
            return false;
        }
        ++m_pos;
        out.clear();

        while (m_pos < m_src.size()) {
            const unsigned char uc = static_cast<unsigned char>(m_src[m_pos]);
            if (uc == '"') {
                ++m_pos;
                return true;
            }
            if (uc < 0x20) {
                return false;
            }
            if (uc != '\\') {
                out.push_back(static_cast<char>(uc));
                ++m_pos;
                continue;
            }

            ++m_pos;
            if (m_pos >= m_src.size()) {
                return false;
            }
            const char esc = m_src[m_pos++];
            switch (esc) {
                case '"': out.push_back('"'); break;
                case '\\': out.push_back('\\'); break;
                case '/': out.push_back('/'); break;
                case 'b': out.push_back('\b'); break;
                case 'f': out.push_back('\f'); break;
                case 'n': out.push_back('\n'); break;
                case 'r': out.push_back('\r'); break;
                case 't': out.push_back('\t'); break;
                case 'u': {
                    uint32_t code = 0;
                    if (!ParseHex4(code)) {
                        return false;
                    }
                    if (code >= 0xD800 && code <= 0xDBFF) {
                        // UTF-16 high surrogate must be followed by \uDC00..\uDFFF
                        if (m_pos + 2 > m_src.size() || m_src[m_pos] != '\\' || m_src[m_pos + 1] != 'u') {
                            return false;
                        }
                        m_pos += 2;
                        uint32_t low = 0;
                        if (!ParseHex4(low) || low < 0xDC00 || low > 0xDFFF) {
                            return false;
                        }
                        code = 0x10000U + (((code - 0xD800U) << 10) | (low - 0xDC00U));
                    } else if (code >= 0xDC00 && code <= 0xDFFF) {
                        return false;
                    }
                    AppendCodepointUtf8(code, out);
                    break;
                }
                default:
                    return false;
            }
        }
        return false;
    }

    bool ParseNumber(JsonValue& out) {
        const size_t start = m_pos;
        if (m_src[m_pos] == '-') {
            ++m_pos;
            if (m_pos >= m_src.size()) {
                return false;
            }
        }

        if (m_src[m_pos] == '0') {
            ++m_pos;
            if (m_pos < m_src.size() && m_src[m_pos] >= '0' && m_src[m_pos] <= '9') {
                return false;
            }
        } else if (m_src[m_pos] >= '1' && m_src[m_pos] <= '9') {
            while (m_pos < m_src.size() && m_src[m_pos] >= '0' && m_src[m_pos] <= '9') {
                ++m_pos;
            }
        } else {
            return false;
        }

        bool isFloat = false;
        if (m_pos < m_src.size() && m_src[m_pos] == '.') {
            isFloat = true;
            ++m_pos;
            if (m_pos >= m_src.size() || m_src[m_pos] < '0' || m_src[m_pos] > '9') {
                return false;
            }
            while (m_pos < m_src.size() && m_src[m_pos] >= '0' && m_src[m_pos] <= '9') {
                ++m_pos;
            }
        }

        if (m_pos < m_src.size() && (m_src[m_pos] == 'e' || m_src[m_pos] == 'E')) {
            isFloat = true;
            ++m_pos;
            if (m_pos < m_src.size() && (m_src[m_pos] == '+' || m_src[m_pos] == '-')) {
                ++m_pos;
            }
            if (m_pos >= m_src.size() || m_src[m_pos] < '0' || m_src[m_pos] > '9') {
                return false;
            }
            while (m_pos < m_src.size() && m_src[m_pos] >= '0' && m_src[m_pos] <= '9') {
                ++m_pos;
            }
        }

        const std::string_view token = m_src.substr(start, m_pos - start);
        if (!isFloat) {
            int64_t iv = 0;
            const auto [ptr, ec] = std::from_chars(token.data(), token.data() + token.size(), iv);
            if (ec == std::errc{} && ptr == token.data() + token.size()) {
                out = JsonValue(iv);
                return true;
            }
        }

        double dv = 0.0;
        const auto [ptr, ec] = std::from_chars(token.data(), token.data() + token.size(), dv);
        if (ec != std::errc{} || ptr != token.data() + token.size() || !std::isfinite(dv)) {
            return false;
        }
        out = JsonValue(dv);
        return true;
    }

    bool ParseArray(JsonValue& out, int depth) {
        ++m_pos; // '['
        JsonArray arr;
        SkipWhitespace();
        if (m_pos < m_src.size() && m_src[m_pos] == ']') {
            ++m_pos;
            out = JsonValue(std::move(arr));
            return true;
        }

        for (;;) {
            SkipWhitespace();
            JsonValue elem;
            if (!ParseValue(elem, depth)) {
                return false;
            }
            arr.push_back(std::move(elem));
            SkipWhitespace();
            if (m_pos >= m_src.size()) {
                return false;
            }
            if (m_src[m_pos] == ']') {
                ++m_pos;
                out = JsonValue(std::move(arr));
                return true;
            }
            if (m_src[m_pos] != ',') {
                return false;
            }
            ++m_pos;
        }
    }

    bool ParseObject(JsonValue& out, int depth) {
        ++m_pos; // '{'
        JsonObject obj;
        SkipWhitespace();
        if (m_pos < m_src.size() && m_src[m_pos] == '}') {
            ++m_pos;
            out = JsonValue(std::move(obj));
            return true;
        }

        for (;;) {
            SkipWhitespace();
            std::string key;
            if (!ParseString(key)) {
                return false;
            }
            SkipWhitespace();
            if (m_pos >= m_src.size() || m_src[m_pos] != ':') {
                return false;
            }
            ++m_pos;
            SkipWhitespace();
            JsonValue val;
            if (!ParseValue(val, depth)) {
                return false;
            }
            SetField(obj, key, std::move(val));
            SkipWhitespace();
            if (m_pos >= m_src.size()) {
                return false;
            }
            if (m_src[m_pos] == '}') {
                ++m_pos;
                out = JsonValue(std::move(obj));
                return true;
            }
            if (m_src[m_pos] != ',') {
                return false;
            }
            ++m_pos;
        }
    }

    std::string_view m_src;
    size_t m_pos = 0;
};

void AppendEscapedString(std::string_view s, std::string& out) {
    static constexpr char kHex[] = "0123456789abcdef";
    out.push_back('"');
    for (unsigned char c : s) {
        switch (c) {
            case '"': out.append("\\\""); break;
            case '\\': out.append("\\\\"); break;
            case '\b': out.append("\\b"); break;
            case '\f': out.append("\\f"); break;
            case '\n': out.append("\\n"); break;
            case '\r': out.append("\\r"); break;
            case '\t': out.append("\\t"); break;
            default:
                if (c < 0x20) {
                    out.append("\\u00");
                    out.push_back(kHex[(c >> 4) & 0x0F]);
                    out.push_back(kHex[c & 0x0F]);
                } else {
                    out.push_back(static_cast<char>(c));
                }
                break;
        }
    }
    out.push_back('"');
}

void SerializeValue(const JsonValue& val, std::string& out, int indentLevel) {
    auto appendIndent = [&out](int level) {
        out.append(static_cast<size_t>(level) * 2, ' ');
    };

    if (std::holds_alternative<std::nullptr_t>(val.data)) {
        out.append("null");
    } else if (const auto* b = std::get_if<bool>(&val.data)) {
        out.append(*b ? "true" : "false");
    } else if (const auto* iv = std::get_if<int64_t>(&val.data)) {
        char buf[32]{};
        const auto [ptr, ec] = std::to_chars(buf, buf + sizeof(buf), *iv);
        if (ec == std::errc{}) {
            out.append(buf, static_cast<size_t>(ptr - buf));
        } else {
            out.push_back('0');
        }
    } else if (const auto* dv = std::get_if<double>(&val.data)) {
        if (!std::isfinite(*dv)) {
            out.append("0");
        } else {
            char buf[64]{};
            const auto [ptr, ec] = std::to_chars(buf, buf + sizeof(buf), *dv);
            if (ec == std::errc{}) {
                out.append(buf, static_cast<size_t>(ptr - buf));
            } else {
                out.push_back('0');
            }
        }
    } else if (const auto* s = std::get_if<std::string>(&val.data)) {
        AppendEscapedString(*s, out);
    } else if (const auto* arr = std::get_if<JsonArray>(&val.data)) {
        if (arr->empty()) {
            out.append("[]");
            return;
        }
        out.append("[\n");
        for (size_t i = 0; i < arr->size(); ++i) {
            appendIndent(indentLevel + 1);
            SerializeValue((*arr)[i], out, indentLevel + 1);
            if (i + 1 < arr->size()) {
                out.push_back(',');
            }
            out.push_back('\n');
        }
        appendIndent(indentLevel);
        out.push_back(']');
    } else if (const auto* obj = std::get_if<JsonObject>(&val.data)) {
        if (obj->empty()) {
            out.append("{}");
            return;
        }
        out.append("{\n");
        for (size_t i = 0; i < obj->size(); ++i) {
            appendIndent(indentLevel + 1);
            AppendEscapedString((*obj)[i].first, out);
            out.append(": ");
            SerializeValue((*obj)[i].second, out, indentLevel + 1);
            if (i + 1 < obj->size()) {
                out.push_back(',');
            }
            out.push_back('\n');
        }
        appendIndent(indentLevel);
        out.push_back('}');
    }
}

std::string SerializeJson(const JsonValue& root) {
    std::string out;
    out.reserve(1024);
    SerializeValue(root, out, 0);
    out.push_back('\n');
    return out;
}

// ============================================================================
// Typed Deserialization Helpers
// ============================================================================

bool GetBool(const JsonObject& obj, std::string_view key, bool def) {
    if (const JsonValue* v = FindField(obj, key)) {
        if (const auto* b = std::get_if<bool>(&v->data)) {
            return *b;
        }
    }
    return def;
}

int32_t GetInt32(const JsonObject& obj, std::string_view key, int32_t def) {
    if (const JsonValue* v = FindField(obj, key)) {
        if (const auto* iv = std::get_if<int64_t>(&v->data)) {
            return static_cast<int32_t>(std::clamp<int64_t>(
                *iv,
                (std::numeric_limits<int32_t>::min)(),
                (std::numeric_limits<int32_t>::max)()));
        }
        if (const auto* dv = std::get_if<double>(&v->data)) {
            if (std::isfinite(*dv)) {
                return static_cast<int32_t>(std::clamp<double>(
                    *dv,
                    static_cast<double>((std::numeric_limits<int32_t>::min)()),
                    static_cast<double>((std::numeric_limits<int32_t>::max)())));
            }
        }
    }
    return def;
}

uint32_t GetUInt32(const JsonObject& obj, std::string_view key, uint32_t def) {
    if (const JsonValue* v = FindField(obj, key)) {
        if (const auto* iv = std::get_if<int64_t>(&v->data)) {
            return static_cast<uint32_t>(std::clamp<int64_t>(
                *iv,
                0,
                static_cast<int64_t>((std::numeric_limits<uint32_t>::max)())));
        }
        if (const auto* dv = std::get_if<double>(&v->data)) {
            if (std::isfinite(*dv)) {
                return static_cast<uint32_t>(std::clamp<double>(
                    *dv,
                    0.0,
                    static_cast<double>((std::numeric_limits<uint32_t>::max)())));
            }
        }
    }
    return def;
}

double GetDouble(const JsonObject& obj, std::string_view key, double def) {
    if (const JsonValue* v = FindField(obj, key)) {
        if (const auto* dv = std::get_if<double>(&v->data)) {
            return std::isfinite(*dv) ? *dv : def;
        }
        if (const auto* iv = std::get_if<int64_t>(&v->data)) {
            return static_cast<double>(*iv);
        }
    }
    return def;
}

std::wstring GetWString(const JsonObject& obj, std::string_view key, const std::wstring& def) {
    if (const JsonValue* v = FindField(obj, key)) {
        if (const auto* s = std::get_if<std::string>(&v->data)) {
            return Utf8ToWide(*s);
        }
    }
    return def;
}

template <typename EnumT>
EnumT GetEnum(const JsonObject& obj, std::string_view key, EnumT def, int32_t minVal, int32_t maxVal) {
    const int32_t raw = GetInt32(obj, key, static_cast<int32_t>(def));
    if (raw < minVal || raw > maxVal) {
        return def;
    }
    return static_cast<EnumT>(raw);
}

// ============================================================================
// Domain Struct Serialization / Deserialization
// ============================================================================

JsonValue ToJson(const NaturalPacingConfig& cfg) {
    JsonObject obj;
    obj.emplace_back("enabled", cfg.enabled);
    obj.emplace_back("jitterPercent", cfg.jitterPercent);
    obj.emplace_back("holdMinMs", cfg.holdMinMs);
    obj.emplace_back("holdMaxMs", cfg.holdMaxMs);
    obj.emplace_back("driftEnabled", cfg.driftEnabled);
    obj.emplace_back("driftRadiusPx", cfg.driftRadiusPx);
    return obj;
}

NaturalPacingConfig PacingFromJson(const JsonObject& obj) {
    NaturalPacingConfig cfg;
    cfg.enabled = GetBool(obj, "enabled", cfg.enabled);
    cfg.jitterPercent = GetDouble(obj, "jitterPercent", cfg.jitterPercent);
    cfg.holdMinMs = GetInt32(obj, "holdMinMs", cfg.holdMinMs);
    cfg.holdMaxMs = GetInt32(obj, "holdMaxMs", cfg.holdMaxMs);
    cfg.driftEnabled = GetBool(obj, "driftEnabled", cfg.driftEnabled);
    cfg.driftRadiusPx = GetInt32(obj, "driftRadiusPx", cfg.driftRadiusPx);
    return cfg;
}

JsonValue ToJson(const ClickPoint& pt) {
    JsonObject obj;
    obj.emplace_back("x", pt.x);
    obj.emplace_back("y", pt.y);
    obj.emplace_back("button", static_cast<int32_t>(pt.button));
    obj.emplace_back("clickCount", pt.clickCount);
    obj.emplace_back("delayAfterMs", pt.delayAfterMs);
    obj.emplace_back("label", WideToUtf8(pt.label));
    return obj;
}

ClickPoint ClickPointFromJson(const JsonObject& obj) {
    ClickPoint pt;
    pt.x = GetInt32(obj, "x", pt.x);
    pt.y = GetInt32(obj, "y", pt.y);
    pt.button = GetEnum(obj, "button", pt.button, 0, 4);
    pt.clickCount = GetInt32(obj, "clickCount", pt.clickCount);
    pt.delayAfterMs = GetInt32(obj, "delayAfterMs", pt.delayAfterMs);
    pt.label = GetWString(obj, "label", pt.label);
    return pt;
}

JsonValue ToJson(const ClickerConfig& cfg) {
    JsonObject obj;
    obj.emplace_back("intervalMs", cfg.intervalMs);
    obj.emplace_back("maxCpsCap", cfg.maxCpsCap);
    obj.emplace_back("button", static_cast<int32_t>(cfg.button));
    obj.emplace_back("action", static_cast<int32_t>(cfg.action));
    obj.emplace_back("triggerMode", static_cast<int32_t>(cfg.triggerMode));
    obj.emplace_back("burstCount", cfg.burstCount);
    obj.emplace_back("targetMode", static_cast<int32_t>(cfg.targetMode));
    obj.emplace_back("fixedX", cfg.fixedX);
    obj.emplace_back("fixedY", cfg.fixedY);

    JsonArray pts;
    pts.reserve(cfg.multiPoints.size());
    for (const auto& pt : cfg.multiPoints) {
        pts.push_back(ToJson(pt));
    }
    obj.emplace_back("multiPoints", std::move(pts));

    obj.emplace_back("repeatMode", static_cast<int32_t>(cfg.repeatMode));
    obj.emplace_back("repeatCount", cfg.repeatCount);
    obj.emplace_back("repeatDurationSec", cfg.repeatDurationSec);
    obj.emplace_back("startCountdownSec", cfg.startCountdownSec);
    obj.emplace_back("pacing", ToJson(cfg.pacing));
    return obj;
}

ClickerConfig ClickerFromJson(const JsonObject& obj) {
    ClickerConfig cfg;
    cfg.intervalMs = GetDouble(obj, "intervalMs", cfg.intervalMs);
    cfg.maxCpsCap = GetDouble(obj, "maxCpsCap", cfg.maxCpsCap);
    cfg.button = GetEnum(obj, "button", cfg.button, 0, 4);
    cfg.action = GetEnum(obj, "action", cfg.action, 0, 3);
    cfg.triggerMode = GetEnum(obj, "triggerMode", cfg.triggerMode, 0, 2);
    cfg.burstCount = GetInt32(obj, "burstCount", cfg.burstCount);
    cfg.targetMode = GetEnum(obj, "targetMode", cfg.targetMode, 0, 2);
    cfg.fixedX = GetInt32(obj, "fixedX", cfg.fixedX);
    cfg.fixedY = GetInt32(obj, "fixedY", cfg.fixedY);

    if (const JsonValue* ptsVal = FindField(obj, "multiPoints")) {
        if (const JsonArray* ptsArr = ptsVal->AsArray()) {
            cfg.multiPoints.reserve(ptsArr->size());
            for (const auto& elem : *ptsArr) {
                if (const JsonObject* ptObj = elem.AsObject()) {
                    cfg.multiPoints.push_back(ClickPointFromJson(*ptObj));
                }
            }
        }
    }

    cfg.repeatMode = GetEnum(obj, "repeatMode", cfg.repeatMode, 0, 2);
    cfg.repeatCount = GetInt32(obj, "repeatCount", cfg.repeatCount);
    cfg.repeatDurationSec = GetDouble(obj, "repeatDurationSec", cfg.repeatDurationSec);
    cfg.startCountdownSec = GetInt32(obj, "startCountdownSec", cfg.startCountdownSec);

    if (const JsonValue* pacingVal = FindField(obj, "pacing")) {
        if (const JsonObject* pacingObj = pacingVal->AsObject()) {
            cfg.pacing = PacingFromJson(*pacingObj);
        }
    }
    return cfg;
}

JsonValue ToJson(const MacroRecordFilters& f) {
    JsonObject obj;
    obj.emplace_back("recordClicks", f.recordClicks);
    obj.emplace_back("recordScroll", f.recordScroll);
    obj.emplace_back("recordKeys", f.recordKeys);
    obj.emplace_back("recordMoves", f.recordMoves);
    obj.emplace_back("recordDelays", f.recordDelays);
    obj.emplace_back("moveSampleMs", f.moveSampleMs);
    return obj;
}

MacroRecordFilters FiltersFromJson(const JsonObject& obj) {
    MacroRecordFilters f;
    f.recordClicks = GetBool(obj, "recordClicks", f.recordClicks);
    f.recordScroll = GetBool(obj, "recordScroll", f.recordScroll);
    f.recordKeys = GetBool(obj, "recordKeys", f.recordKeys);
    f.recordMoves = GetBool(obj, "recordMoves", f.recordMoves);
    f.recordDelays = GetBool(obj, "recordDelays", f.recordDelays);
    f.moveSampleMs = GetInt32(obj, "moveSampleMs", f.moveSampleMs);
    return f;
}

JsonValue ToJson(const MacroPlaybackConfig& p) {
    JsonObject obj;
    obj.emplace_back("speedMultiplier", p.speedMultiplier);
    obj.emplace_back("repeatMode", static_cast<int32_t>(p.repeatMode));
    obj.emplace_back("loopCount", p.loopCount);
    obj.emplace_back("repeatDurationSec", p.repeatDurationSec);
    obj.emplace_back("pacing", ToJson(p.pacing));
    return obj;
}

MacroPlaybackConfig PlaybackFromJson(const JsonObject& obj) {
    MacroPlaybackConfig p;
    p.speedMultiplier = GetDouble(obj, "speedMultiplier", p.speedMultiplier);
    p.repeatMode = GetEnum(obj, "repeatMode", p.repeatMode, 0, 2);
    p.loopCount = GetInt32(obj, "loopCount", p.loopCount);
    p.repeatDurationSec = GetDouble(obj, "repeatDurationSec", p.repeatDurationSec);
    if (const JsonValue* pacingVal = FindField(obj, "pacing")) {
        if (const JsonObject* pacingObj = pacingVal->AsObject()) {
            p.pacing = PacingFromJson(*pacingObj);
        }
    }
    return p;
}

JsonValue ToJson(const HotkeyBinding& hk) {
    JsonObject obj;
    obj.emplace_back("vkCode", hk.vkCode);
    obj.emplace_back("modifiers", hk.modifiers);
    obj.emplace_back("isMouseButton", hk.isMouseButton);
    return obj;
}

HotkeyBinding HotkeyBindingFromJson(const JsonObject& obj, HotkeyBinding def) {
    def.vkCode = GetUInt32(obj, "vkCode", def.vkCode);
    def.modifiers = GetUInt32(obj, "modifiers", def.modifiers);
    def.isMouseButton = GetBool(obj, "isMouseButton", def.isMouseButton);
    return def;
}

JsonValue ToJson(const HotkeyConfig& hk) {
    JsonObject obj;
    obj.emplace_back("clickerToggle", ToJson(hk.clickerToggle));
    obj.emplace_back("macroRecord", ToJson(hk.macroRecord));
    obj.emplace_back("macroPlay", ToJson(hk.macroPlay));
    obj.emplace_back("emergencyStop", ToJson(hk.emergencyStop));
    return obj;
}

HotkeyConfig HotkeysFromJson(const JsonObject& obj) {
    HotkeyConfig hk;
    if (const JsonValue* v = FindField(obj, "clickerToggle"); v && v->AsObject()) {
        hk.clickerToggle = HotkeyBindingFromJson(*v->AsObject(), hk.clickerToggle);
    }
    if (const JsonValue* v = FindField(obj, "macroRecord"); v && v->AsObject()) {
        hk.macroRecord = HotkeyBindingFromJson(*v->AsObject(), hk.macroRecord);
    }
    if (const JsonValue* v = FindField(obj, "macroPlay"); v && v->AsObject()) {
        hk.macroPlay = HotkeyBindingFromJson(*v->AsObject(), hk.macroPlay);
    }
    if (const JsonValue* v = FindField(obj, "emergencyStop"); v && v->AsObject()) {
        hk.emergencyStop = HotkeyBindingFromJson(*v->AsObject(), hk.emergencyStop);
    }
    return hk;
}

JsonValue ToJson(const SafetyConfig& s) {
    JsonObject obj;
    obj.emplace_back("windowLockEnabled", s.windowLockEnabled);
    obj.emplace_back("lockedWindowTitle", WideToUtf8(s.lockedWindowTitle));
    obj.emplace_back("lockedWindowClass", WideToUtf8(s.lockedWindowClass));
    obj.emplace_back("lockedProcessName", WideToUtf8(s.lockedProcessName));
    obj.emplace_back("backgroundWindowMode", s.backgroundWindowMode);
    obj.emplace_back("antiAfkEnabled", s.antiAfkEnabled);
    obj.emplace_back("antiAfkIntervalSec", s.antiAfkIntervalSec);
    obj.emplace_back("antiAfkAction", static_cast<int32_t>(s.antiAfkAction));
    obj.emplace_back("antiAfkKeyVk", static_cast<int32_t>(s.antiAfkKeyVk));
    obj.emplace_back("antiAfkMouseButton", static_cast<int32_t>(s.antiAfkMouseButton));
    obj.emplace_back("antiAfkUsePos", s.antiAfkUsePos);
    obj.emplace_back("antiAfkX", s.antiAfkX);
    obj.emplace_back("antiAfkY", s.antiAfkY);
    obj.emplace_back("antiAfkMacroName", WideToUtf8(s.antiAfkMacroName));
    obj.emplace_back("cornerFlickFailsafe", s.cornerFlickFailsafe);
    obj.emplace_back("cornerFlickSizePx", s.cornerFlickSizePx);
    obj.emplace_back("minimizeToTray", s.minimizeToTray);
    obj.emplace_back("miniHudEnabled", s.miniHudEnabled);
    obj.emplace_back("themeMode", s.themeMode);
    obj.emplace_back("accentPreset", s.accentPreset);
    obj.emplace_back("hudCompact", s.hudCompact);
    obj.emplace_back("hudShowStatus", s.hudShowStatus);
    obj.emplace_back("hudShowClicks", s.hudShowClicks);
    obj.emplace_back("hudShowCps", s.hudShowCps);
    obj.emplace_back("hudShowStartStop", s.hudShowStartStop);
    obj.emplace_back("hudShowRecord", s.hudShowRecord);
    obj.emplace_back("hudShowOpen", s.hudShowOpen);
    return obj;
}

SafetyConfig SafetyFromJson(const JsonObject& obj) {
    SafetyConfig s;
    s.windowLockEnabled = GetBool(obj, "windowLockEnabled", s.windowLockEnabled);
    s.lockedWindowTitle = GetWString(obj, "lockedWindowTitle", s.lockedWindowTitle);
    s.lockedWindowClass = GetWString(obj, "lockedWindowClass", s.lockedWindowClass);
    s.lockedProcessName = GetWString(obj, "lockedProcessName", s.lockedProcessName);
    s.backgroundWindowMode = GetBool(obj, "backgroundWindowMode", s.backgroundWindowMode);
    s.antiAfkEnabled = GetBool(obj, "antiAfkEnabled", s.antiAfkEnabled);
    s.antiAfkIntervalSec = std::clamp(GetInt32(obj, "antiAfkIntervalSec", s.antiAfkIntervalSec), 1, 3600);
    s.antiAfkAction = static_cast<AntiAfkAction>(std::clamp(GetInt32(obj, "antiAfkAction", 0), 0, 2));
    s.antiAfkKeyVk = static_cast<uint32_t>(std::clamp(GetInt32(obj, "antiAfkKeyVk", 0x20), 1, 255));
    s.antiAfkMouseButton = static_cast<MouseButton>(std::clamp(GetInt32(obj, "antiAfkMouseButton", 0), 0, 4));
    s.antiAfkUsePos = GetBool(obj, "antiAfkUsePos", s.antiAfkUsePos);
    s.antiAfkX = GetInt32(obj, "antiAfkX", s.antiAfkX);
    s.antiAfkY = GetInt32(obj, "antiAfkY", s.antiAfkY);
    s.antiAfkMacroName = GetWString(obj, "antiAfkMacroName", s.antiAfkMacroName);
    s.cornerFlickFailsafe = GetBool(obj, "cornerFlickFailsafe", s.cornerFlickFailsafe);
    s.cornerFlickSizePx = GetInt32(obj, "cornerFlickSizePx", s.cornerFlickSizePx);
    s.minimizeToTray = GetBool(obj, "minimizeToTray", s.minimizeToTray);
    s.miniHudEnabled = GetBool(obj, "miniHudEnabled", s.miniHudEnabled);
    s.themeMode = GetInt32(obj, "themeMode", s.themeMode);
    s.accentPreset = std::clamp(GetInt32(obj, "accentPreset", 0), 0, kThemePresetCount - 1);
    s.hudCompact = GetBool(obj, "hudCompact", s.hudCompact);
    s.hudShowStatus = GetBool(obj, "hudShowStatus", s.hudShowStatus);
    s.hudShowClicks = GetBool(obj, "hudShowClicks", s.hudShowClicks);
    s.hudShowCps = GetBool(obj, "hudShowCps", s.hudShowCps);
    s.hudShowStartStop = GetBool(obj, "hudShowStartStop", s.hudShowStartStop);
    s.hudShowRecord = GetBool(obj, "hudShowRecord", s.hudShowRecord);
    s.hudShowOpen = GetBool(obj, "hudShowOpen", s.hudShowOpen);
    return s;
}

JsonValue ToJson(const AppConfig& cfg) {
    JsonObject obj;
    obj.emplace_back("clicker", ToJson(cfg.clicker));
    obj.emplace_back("macroFilters", ToJson(cfg.macroFilters));
    obj.emplace_back("macroPlayback", ToJson(cfg.macroPlayback));
    obj.emplace_back("lastMacroName", WideToUtf8(cfg.lastMacroName));
    obj.emplace_back("hotkeys", ToJson(cfg.hotkeys));
    obj.emplace_back("safety", ToJson(cfg.safety));
    return obj;
}

bool AppConfigFromJson(const JsonValue& root, AppConfig& outCfg) {
    const JsonObject* obj = root.AsObject();
    if (obj == nullptr) {
        return false;
    }

    AppConfig cfg;
    if (const JsonValue* v = FindField(*obj, "clicker"); v && v->AsObject()) {
        cfg.clicker = ClickerFromJson(*v->AsObject());
    }
    if (const JsonValue* v = FindField(*obj, "macroFilters"); v && v->AsObject()) {
        cfg.macroFilters = FiltersFromJson(*v->AsObject());
    }
    if (const JsonValue* v = FindField(*obj, "macroPlayback"); v && v->AsObject()) {
        cfg.macroPlayback = PlaybackFromJson(*v->AsObject());
    }
    cfg.lastMacroName = GetWString(*obj, "lastMacroName", cfg.lastMacroName);
    if (const JsonValue* v = FindField(*obj, "hotkeys"); v && v->AsObject()) {
        cfg.hotkeys = HotkeysFromJson(*v->AsObject());
    }
    if (const JsonValue* v = FindField(*obj, "safety"); v && v->AsObject()) {
        cfg.safety = SafetyFromJson(*v->AsObject());
    }

    outCfg = std::move(cfg);
    return true;
}

JsonValue ToJson(const MacroStep& step) {
    JsonObject obj;
    obj.emplace_back("type", static_cast<int32_t>(step.type));
    obj.emplace_back("delayMs", step.delayMs);
    obj.emplace_back("x", step.x);
    obj.emplace_back("y", step.y);
    obj.emplace_back("usePosition", step.usePosition);
    obj.emplace_back("button", static_cast<int32_t>(step.button));
    obj.emplace_back("scrollDelta", step.scrollDelta);
    obj.emplace_back("vkCode", step.vkCode);
    obj.emplace_back("modifiers", step.modifiers);
    obj.emplace_back("text", WideToUtf8(step.text));
    obj.emplace_back("note", WideToUtf8(step.note));
    return obj;
}

MacroStep MacroStepFromJson(const JsonObject& obj) {
    MacroStep step;
    step.type = GetEnum(obj, "type", step.type, 0, 9);
    step.delayMs = GetInt32(obj, "delayMs", step.delayMs);
    step.x = GetInt32(obj, "x", step.x);
    step.y = GetInt32(obj, "y", step.y);
    step.usePosition = GetBool(obj, "usePosition", step.usePosition);
    step.button = GetEnum(obj, "button", step.button, 0, 4);
    step.scrollDelta = GetInt32(obj, "scrollDelta", step.scrollDelta);
    step.vkCode = GetUInt32(obj, "vkCode", step.vkCode);
    step.modifiers = GetUInt32(obj, "modifiers", step.modifiers);
    step.text = GetWString(obj, "text", step.text);
    step.note = GetWString(obj, "note", step.note);
    return step;
}

JsonValue ToJson(const MacroDocument& doc) {
    JsonObject obj;
    obj.emplace_back("name", WideToUtf8(doc.name));

    JsonArray steps;
    steps.reserve(doc.steps.size());
    for (const auto& s : doc.steps) {
        steps.push_back(ToJson(s));
    }
    obj.emplace_back("steps", std::move(steps));
    obj.emplace_back("playback", ToJson(doc.playback));
    return obj;
}

bool MacroDocumentFromJson(const JsonValue& root, const std::wstring& fallbackName, MacroDocument& outDoc) {
    const JsonObject* obj = root.AsObject();
    if (obj == nullptr) {
        return false;
    }

    MacroDocument doc;
    doc.name = GetWString(*obj, "name", fallbackName);
    if (doc.name.empty()) {
        doc.name = fallbackName;
    }

    if (const JsonValue* stepsVal = FindField(*obj, "steps")) {
        if (const JsonArray* stepsArr = stepsVal->AsArray()) {
            doc.steps.reserve(stepsArr->size());
            for (const auto& elem : *stepsArr) {
                if (const JsonObject* stepObj = elem.AsObject()) {
                    doc.steps.push_back(MacroStepFromJson(*stepObj));
                }
            }
        }
    }

    if (const JsonValue* pbVal = FindField(*obj, "playback")) {
        if (const JsonObject* pbObj = pbVal->AsObject()) {
            doc.playback = PlaybackFromJson(*pbObj);
        }
    }

    outDoc = std::move(doc);
    return true;
}

// ============================================================================
// File I/O Helpers
// ============================================================================

bool WriteTextFileAtomic(const fs::path& dstPath, const std::string& utf8Content) {
    std::error_code ec;
    fs::create_directories(dstPath.parent_path(), ec);
    if (ec) {
        return false;
    }

    fs::path tmpPath = dstPath;
    tmpPath += L".tmp";

    {
        std::ofstream ofs(tmpPath, std::ios::binary | std::ios::trunc);
        if (!ofs.is_open()) {
            return false;
        }
        ofs.write(utf8Content.data(), static_cast<std::streamsize>(utf8Content.size()));
        ofs.flush();
        if (!ofs.good()) {
            ofs.close();
            fs::remove(tmpPath, ec);
            return false;
        }
    }

    if (!MoveFileExW(tmpPath.c_str(), dstPath.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        fs::remove(tmpPath, ec);
        return false;
    }
    return true;
}

bool ReadTextFile(const fs::path& path, std::string& outContent) {
    std::ifstream ifs(path, std::ios::binary | std::ios::ate);
    if (!ifs.is_open()) {
        return false;
    }
    const std::streamoff size = ifs.tellg();
    if (size < 0) {
        return false;
    }
    outContent.resize(static_cast<size_t>(size));
    ifs.seekg(0, std::ios::beg);
    if (size > 0) {
        ifs.read(outContent.data(), size);
        if (!ifs.good()) {
            return false;
        }
    }
    return true;
}

bool SaveJsonToFile(const fs::path& path, const JsonValue& root) {
    const std::string text = SerializeJson(root);
    return WriteTextFileAtomic(path, text);
}

bool LoadJsonFromFile(const fs::path& path, JsonValue& outRoot) {
    std::string content;
    if (!ReadTextFile(path, content)) {
        return false;
    }
    JsonParser parser(content);
    return parser.Parse(outRoot);
}

std::optional<fs::path> BuildNamedJsonPath(const fs::path& dir, std::wstring_view name) {
    const auto safeName = SanitizeName(name);
    if (!safeName.has_value()) {
        return std::nullopt;
    }
    fs::path full = dir / (*safeName + L".json");
    if (full.parent_path() != dir) {
        return std::nullopt;
    }
    return full;
}

bool HasJsonExtensionInsensitive(const fs::path& p) {
    const std::wstring ext = p.extension().wstring();
    if (ext.size() != 5) {
        return false;
    }
    return ext[0] == L'.' &&
        (ext[1] == L'j' || ext[1] == L'J') &&
        (ext[2] == L's' || ext[2] == L'S') &&
        (ext[3] == L'o' || ext[3] == L'O') &&
        (ext[4] == L'n' || ext[4] == L'N');
}

std::vector<std::wstring> ListJsonStemsInDir(const fs::path& dir) {
    std::vector<std::wstring> results;
    std::error_code ec;
    if (!fs::exists(dir, ec) || !fs::is_directory(dir, ec)) {
        return results;
    }

    for (const auto& entry : fs::directory_iterator(dir, ec)) {
        if (ec) {
            break;
        }
        if (entry.is_regular_file(ec) && HasJsonExtensionInsensitive(entry.path())) {
            results.push_back(entry.path().stem().wstring());
        }
    }
    std::sort(results.begin(), results.end());
    return results;
}

} // namespace

void JsonStorage::SetDataRootForTesting(const std::wstring& path) {
    std::lock_guard<std::mutex> lock(DataRootMutex());
    CustomDataRoot() = path;
}

std::wstring JsonStorage::GetDataRoot() {
    std::wstring overridePath;
    {
        std::lock_guard<std::mutex> lock(DataRootMutex());
        overridePath = CustomDataRoot();
    }

    fs::path root;
    fs::path legacyRoot;
    if (!overridePath.empty()) {
        root = fs::path(overridePath);
    } else {
        PWSTR rawAppData = nullptr;
        const HRESULT hr = SHGetKnownFolderPath(FOLDERID_RoamingAppData, KF_FLAG_CREATE, nullptr, &rawAppData);
        if (SUCCEEDED(hr) && rawAppData != nullptr) {
            root = fs::path(rawAppData) / L"Relay";
            legacyRoot = fs::path(rawAppData) / L"BluePulseAutoClicker";
            CoTaskMemFree(rawAppData);
        } else {
            if (rawAppData != nullptr) {
                CoTaskMemFree(rawAppData);
            }
            const DWORD needed = GetEnvironmentVariableW(L"APPDATA", nullptr, 0);
            if (needed > 0) {
                std::wstring envBuf(needed, L'\0');
                const DWORD written = GetEnvironmentVariableW(L"APPDATA", envBuf.data(), needed);
                if (written > 0 && written < needed) {
                    envBuf.resize(written);
                    root = fs::path(envBuf) / L"Relay";
                    legacyRoot = fs::path(envBuf) / L"BluePulseAutoClicker";
                }
            }
            if (root.empty()) {
                std::error_code ec;
                root = fs::current_path(ec) / L"Relay";
            }
        }
    }

    std::error_code ec;
    // One-time migration from legacy BluePulseAutoClicker folder so existing users keep settings/macros
    if (!legacyRoot.empty() && !fs::exists(root / L"session.json", ec) && fs::exists(legacyRoot, ec)) {
        fs::create_directories(root, ec);
        fs::copy(legacyRoot, root, fs::copy_options::recursive | fs::copy_options::skip_existing, ec);
    }
    fs::create_directories(root, ec);
    fs::create_directories(root / L"profiles", ec);
    fs::create_directories(root / L"macros", ec);
    return root.wstring();
}

bool JsonStorage::SaveSession(const AppConfig& cfg) {
    const fs::path path = fs::path(GetDataRoot()) / L"session.json";
    return SaveJsonToFile(path, ToJson(cfg));
}

bool JsonStorage::LoadSession(AppConfig& outCfg) {
    const fs::path path = fs::path(GetDataRoot()) / L"session.json";
    JsonValue root;
    if (!LoadJsonFromFile(path, root)) {
        return false;
    }
    return AppConfigFromJson(root, outCfg);
}

bool JsonStorage::SaveProfile(const std::wstring& name, const AppConfig& cfg) {
    const fs::path dir = fs::path(GetDataRoot()) / L"profiles";
    const auto path = BuildNamedJsonPath(dir, name);
    if (!path.has_value()) {
        return false;
    }
    return SaveJsonToFile(*path, ToJson(cfg));
}

bool JsonStorage::LoadProfile(const std::wstring& name, AppConfig& outCfg) {
    const fs::path dir = fs::path(GetDataRoot()) / L"profiles";
    const auto path = BuildNamedJsonPath(dir, name);
    if (!path.has_value()) {
        return false;
    }
    JsonValue root;
    if (!LoadJsonFromFile(*path, root)) {
        return false;
    }
    return AppConfigFromJson(root, outCfg);
}

bool JsonStorage::DeleteProfile(const std::wstring& name) {
    const fs::path dir = fs::path(GetDataRoot()) / L"profiles";
    const auto path = BuildNamedJsonPath(dir, name);
    if (!path.has_value()) {
        return false;
    }
    std::error_code ec;
    return fs::remove(*path, ec);
}

std::vector<std::wstring> JsonStorage::ListProfiles() {
    const fs::path dir = fs::path(GetDataRoot()) / L"profiles";
    return ListJsonStemsInDir(dir);
}

bool JsonStorage::SaveMacro(const MacroDocument& doc) {
    const fs::path dir = fs::path(GetDataRoot()) / L"macros";
    const auto path = BuildNamedJsonPath(dir, doc.name);
    if (!path.has_value()) {
        return false;
    }
    return SaveJsonToFile(*path, ToJson(doc));
}

bool JsonStorage::LoadMacro(const std::wstring& name, MacroDocument& outDoc) {
    const fs::path dir = fs::path(GetDataRoot()) / L"macros";
    const auto path = BuildNamedJsonPath(dir, name);
    if (!path.has_value()) {
        return false;
    }
    JsonValue root;
    if (!LoadJsonFromFile(*path, root)) {
        return false;
    }
    return MacroDocumentFromJson(root, name, outDoc);
}

bool JsonStorage::DeleteMacro(const std::wstring& name) {
    const fs::path dir = fs::path(GetDataRoot()) / L"macros";
    const auto path = BuildNamedJsonPath(dir, name);
    if (!path.has_value()) {
        return false;
    }
    std::error_code ec;
    return fs::remove(*path, ec);
}

std::vector<std::wstring> JsonStorage::ListMacros() {
    const fs::path dir = fs::path(GetDataRoot()) / L"macros";
    return ListJsonStemsInDir(dir);
}

} // namespace bp
