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
    void SetHotkeyTexts(const std::wstring& recKey, const std::wstring& playKey);
    void ApplyAccentPreset(int32_t presetIdx);

private:
    void BuildUi();
    void RefreshStepList(int32_t selectIndex = -1);
    void LoadSelectedStepIntoEditor();
    void ApplyEditorToSelectedStep();
    void InsertStepAfterSelection(MacroStep step);
    void RefreshMacroLibrary();
    void UpdateVisibility();
    void UpdateStatusSummary();
    void NotifyConfigChanged();

    MacroDocument& m_doc;
    MacroRecordFilters& m_filters;
    winrt::Microsoft::UI::Dispatching::DispatcherQueue m_dispatcher;
    std::function<void()> m_onConfigChanged;
    std::function<void()> m_onRecordToggle;
    std::function<void()> m_onPlayToggle;
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);

    bool m_syncing = false;
    bool m_capturingStepKey = false;
    bool m_capturingKeySequence = false;
    uint32_t m_editVkCode = 'A';
    uint32_t m_editModifiers = 0;
    EngineState m_state = EngineState::Idle;
    std::wstring m_recKeyLabel = L"F7";
    std::wstring m_playKeyLabel = L"F8";

    winrt::Microsoft::UI::Xaml::Controls::Grid m_root{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Border m_footerCard{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_pickPosBtn{ nullptr };
    int32_t m_accentPreset = 0;

    // Top bar + filters
    winrt::Microsoft::UI::Xaml::Controls::Button m_recordBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_playBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_clearBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_statusText{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterClicks{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterScroll{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterKeys{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterMoves{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::CheckBox m_filterDelays{ nullptr };

    // Timeline + manual sequence builder + context-aware inline editor
    winrt::Microsoft::UI::Xaml::Controls::ListView m_stepList{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_emptyHint{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_captureSeqBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_captureSeqHint{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_copyBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_upBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_downBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_delBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Border m_editorCard{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_editDelayBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_editBtnCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_editXBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_editYBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_editPickBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::Button m_editKeyBtn{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBox m_editTextBox{ nullptr };

    // Playback options
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_speedBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_repeatCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_loopCountBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::NumberBox m_durationBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ToggleSwitch m_humanizeToggle{ nullptr };

    // Saved macro library
    winrt::Microsoft::UI::Xaml::Controls::TextBox m_nameBox{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::ComboBox m_savedCombo{ nullptr };
    winrt::Microsoft::UI::Xaml::Controls::TextBlock m_libraryStatus{ nullptr };
};

} // namespace bp::ui
