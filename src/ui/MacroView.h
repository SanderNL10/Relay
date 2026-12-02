#pragma once

#include "pch.h"
#include "core/Types.h"

namespace bp::ui {

class MacroView {
public:
    MacroView(
        MacroDocument& doc,
        MacroRecordFilters& filters,
        winrt::Microsoft::UI::Dispatching::DispatcherQueue dispatcher,
        std::function<void()> onConfigChanged,
        std::function<void()> onRecordToggle,
        std::function<void()> onPlayToggle);
    ~MacroView();

    MacroView(const MacroView&) = delete;
    MacroView& operator=(const MacroView&) = delete;

    winrt::Microsoft::UI::Xaml::UIElement Root() const;
    void SyncFromDocument();
    void AppendRecordedStep(const MacroStep& step);
    void UpdateLiveStats(const LiveStats& stats);

private:
    void BuildUi();
    void BuildActionBarCard(winrt::Microsoft::UI::Xaml::Controls::StackPanel& parent);
    void BuildTimelineCard(winrt::Microsoft::UI::Xaml::Controls::StackPanel& parent);
    void BuildPlaybackCard(winrt::Microsoft::UI::Xaml::Controls::StackPanel& parent);
    void BuildLibraryCard(winrt::Microsoft::UI::Xaml::Controls::StackPanel& parent);

    void RefreshTimelineList(int32_t selectIndex);
    void LoadSelectedStepIntoEditor();
    void UpdateEditorVisibilityForType(MacroStepType type);
    void ApplyEditorToSelectedStep();
    void InsertStepAfterSelection(MacroStep step);
    void RefreshSavedMacrosList(const std::wstring& selectName = L"");
    void UpdateStatusSummary();
    void UpdateRepeatModeEnabledState();
    void NotifyConfigChanged();

    MacroDocument& m_doc;
    MacroRecordFilters& m_filters;
    winrt::Microsoft::UI::Dispatching::DispatcherQueue m_dispatcher;
    std::function<void()> m_onConfigChanged;
    std::function<void()> m_onRecordToggle;
    std::function<void()> m_onPlayToggle;

    std::shared_ptr<std::atomic<bool>> m_alive;
    bool m_updatingUi = false;
    EngineState m_currentState = EngineState::Idle;
    LiveStats m_lastStats{};

    winrt::Microsoft::UI::Xaml::Controls::ScrollViewer m_root{ nullptr };

    // 1. Recorder & Playback Action Bar
    winrt::Microsoft::UI::Xaml::Controls::Button m_recordBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_playBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_clearBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_statusText{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterClicks{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterScroll{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterKeys{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterMoves{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterDelays{ nullptr };

    // 2. Timeline & Inline Step Editor
    winrt::Microsoft::UI::Xaml::Controls::ListView m_stepList{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_addClickBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_addKeyBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_addTextBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_addDelayBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_dupBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_upBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_downBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_delBtn{ nullptr };

    winrt::Microsoft::UI::Xaml::Controls::Border m_editorPanel{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_editorHeader{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_stepTypeCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_stepDelayBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_xyRow{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_stepXBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_stepYBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_repickBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_stepButtonCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_stepScrollBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::StackPanel m_keyRow{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_stepCommonKeyCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_stepVkBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_modCtrl{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_modAlt{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_modShift{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBox m_stepTextBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_applyStepBtn{ nullptr };

    // 3. Playback Controls & Natural Pacing
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_speedBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_repeatModeCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_loopCountBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_durationBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ToggleSwitch m_pacingEnable{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_pacingJitterBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_pacingHoldMinBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_pacingHoldMaxBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ToggleSwitch m_pacingDriftEnable{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_pacingDriftRadiusBox{ nullptr };

    // 4. Macro Library (%APPDATA%)
    winrt::Microsoft::UI::Xaml::Controls::TextBox m_macroNameBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_savedMacrosCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_libraryStatusText{ nullptr };
};

} // namespace bp::ui
