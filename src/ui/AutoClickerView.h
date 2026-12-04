#pragma once

#include "pch.h"
#include "core/Types.h"

namespace bp::ui {

class AutoClickerView {
public:
    AutoClickerView(
        ClickerConfig& config,
        winrt::Microsoft::UI::Dispatching::DispatcherQueue dispatcher,
        std::function<void()> onConfigChanged,
        std::function<void()> onStartStopClicked,
        std::function<void(std::function<void(std::wstring)>)> onRebindStartStop);
    ~AutoClickerView();

    AutoClickerView(const AutoClickerView&) = delete;
    AutoClickerView& operator=(const AutoClickerView&) = delete;

    winrt::Microsoft::UI::Xaml::UIElement Root() const;
    void SyncFromConfig();
    void UpdateLiveStats(const LiveStats& stats);
    void SetStartStopHotkeyText(const std::wstring& hotkeyText);
    void ApplyAccentPreset(int32_t presetIdx);

private:
    void BuildUi();
    void SyncIntervalFieldsFromMs();
    void ApplyHmsToConfig();
    void UpdateVisibility();
    void UpdateSummary();
    void RefreshMultiPointList();
    void NotifyConfigChanged();

    ClickerConfig& m_config;
    winrt::Microsoft::UI::Dispatching::DispatcherQueue m_dispatcher;
    std::function<void()> m_onConfigChanged;
    std::function<void()> m_onStartStopClicked;
    std::function<void(std::function<void(std::wstring)>)> m_onRebindStartStop;
    std::wstring m_hotkeyLabel = L"F6";
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
    std::shared_ptr<std::atomic<bool>> m_benchCancel = std::make_shared<std::atomic<bool>>(false);
    bool m_syncing = false;
    bool m_lastActive = false;
    int32_t m_accentPreset = 0;
    uint64_t m_lastDisplayedClicks = UINT64_MAX;
    int32_t m_lastDisplayedCountdown = -1;

    winrt::Microsoft::UI::Xaml::Controls::Grid m_root{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Border m_footerCard{ nullptr };
    std::vector<winrt::Microsoft::UI::Xaml::Controls::TextBlock> m_sectionHeaders;

    // Interval
    winrt::Microsoft::UI::Xaml::Controls::Expander m_precisionExp{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_hoursBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_minutesBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_secondsBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_msBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_cpsBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_maxCapBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_recommendCapBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_recommendHint{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_capWarningText{ nullptr };

    // Action summary + buttons
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_summaryText{ nullptr };

    // Options + Repeat
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_buttonCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_actionCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_repeatCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_repeatCountBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_repeatDurationBox{ nullptr };

    // Cursor position
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_targetCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Border m_fixedCard{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_fixedPanel{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_fixedXBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_fixedYBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Border m_multiCard{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_multiPanel{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ListView m_multiList{ nullptr };

    // Pinned footer action buttons (single toggling Start <-> Stop + Hotkey)
    winrt::Microsoft::UI::Xaml::Controls::Button m_startBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_hotkeyBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_liveStatsText{ nullptr };

    // Simple Advanced expander (collapsed)
    winrt::Microsoft::UI::Xaml::Controls::ToggleSwitch m_humanizeToggle{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_triggerCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_burstCountBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_countdownBox{ nullptr };
};

} // namespace bp::ui
