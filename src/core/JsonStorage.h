#pragma once

#include "core/Types.h"

#include <string>
#include <vector>

namespace bp {

class JsonStorage {
public:
    static void SetDataRootForTesting(const std::wstring& path);
    static std::wstring GetDataRoot();

    static bool SaveSession(const AppConfig& cfg);
    static bool LoadSession(AppConfig& outCfg);

    static bool SaveProfile(const std::wstring& name, const AppConfig& cfg);
    static bool LoadProfile(const std::wstring& name, AppConfig& outCfg);
    static bool DeleteProfile(const std::wstring& name);
    static std::vector<std::wstring> ListProfiles();

    static bool SaveMacro(const MacroDocument& doc);
    static bool LoadMacro(const std::wstring& name, MacroDocument& outDoc);
    static bool DeleteMacro(const std::wstring& name);
    static std::vector<std::wstring> ListMacros();
};

} // namespace bp
