#include "pch.h"
#include "ui/MacroView.h"
#include "core/JsonStorage.h"
#include "win32/PointPickerOverlay.h"

namespace bp::ui {

namespace mux = winrt::Microsoft::UI::Xaml;
namespace muxc = winrt::Microsoft::UI::Xaml::Controls;
namespace muxm = winrt::Microsoft::UI::Xaml::Media;

namespace {

struct CommonKeyEntry {
    const wchar_t* label;
    uint32_t vk;
};

constexpr CommonKeyEntry kCommonKeys[] = {
    { L"Custom VK", 0 },
    { L"Enter", VK_RETURN },
    { L"Space", VK_SPACE },
    { L"Tab", VK_TAB },
    { L"Esc", VK_ESCAPE },
    { L"Backspace", VK_BACK },
    { L"Delete", VK_DELETE },
    { L"Insert", VK_INSERT },
    { L"Home", VK_HOME },
    { L"End", VK_END },
    { L"PgUp", VK_PRIOR },
    { L"PgDn", VK_NEXT },
    { L"Left", VK_LEFT },
    { L"Up", VK_UP },
    { L"Right", VK_RIGHT },
    { L"Down", VK_DOWN },
    { L"F1", VK_F1 }, { L"F2", VK_F2 }, { L"F3", VK_F3 }, { L"F4", VK_F4 },
    { L"F5", VK_F5 }, { L"F6", VK_F6 }, { L"F7", VK_F7 }, { L"F8", VK_F8 },
    { L"F9", VK_F9 }, { L"F10", VK_F10 }, { L"F11", VK_F11 }, { L"F12", VK_F12 },
    { L"A", 'A' }, { L"B", 'B' }, { L"C", 'C' }, { L"D", 'D' }, { L"E", 'E' },
    { L"F", 'F' }, { L"G", 'G' }, { L"H", 'H' }, { L"I", 'I' }, { L"J", 'J' },
    { L"K", 'K' }, { L"L", 'L' }, { L"M", 'M' }, { L"N", 'N' }, { L"O", 'O' },
    { L"P", 'P' }, { L"Q", 'Q' }, { L"R", 'R' }, { L"S", 'S' }, { L"T", 'T' },
    { L"U", 'U' }, { L"V", 'V' }, { L"W", 'W' }, { L"X", 'X' }, { L"Y", 'Y' },
    { L"Z", 'Z' },
    { L"0", '0' }, { L"1", '1' }, { L"2", '2' }, { L"3", '3' }, { L"4", '4' },
    { L"5", '5' }, { L"6", '6' }, { L"7", '7' }, { L"8", '8' }, { L"9", '9' }
};

muxm::Brush GetThemeBrush(const wchar_t* key, winrt::Windows::UI::Color fallback) {
    if (auto app = mux::Application::Current()) {
        auto res = app.Resources();
        if (res.HasKey(winrt::box_value(key))) {
            if (auto b = res.Lookup(winrt::box_value(key)).try_as<muxm::Brush>()) {
                return b;
            }
        }
    }
    return muxm::SolidColorBrush(fallback);
}

void TryApplyStyle(mux::FrameworkElement const& el, const wchar_t* key) {
    if (auto app = mux::Application::Current()) {
        auto res = app.Resources();
        if (res.HasKey(winrt::box_value(key))) {
            if (auto st = res.Lookup(winrt::box_value(key)).try_as<mux::Style>()) {
                el.Style(st);
            }
        }
    }
}

muxc::Border MakeGlassCard(mux::UIElement const& child) {
    muxc::Border b;
    b.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(18, 255, 255, 255)));
    b.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(22, 255, 255, 255)));
    b.BorderThickness({ 1, 1, 1, 1 });
    b.CornerRadius({ 8, 8, 8, 8 });
    b.Padding({ 16, 12, 16, 12 });
    b.Child(child);
    return b;
}

muxc::TextBlock MakeSectionTitle(const wchar_t* text) {
    muxc::TextBlock t;
    t.Text(text);
    t.FontSize(14);
    t.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    t.Foreground(GetThemeBrush(L"AccentIceBrush", winrt::Windows::UI::ColorHelper::FromArgb(255, 154, 208, 255)));
    TryApplyStyle(t, L"SectionTitleStyle");
    return t;
}

muxc::TextBlock MakeFieldLabel(const wchar_t* text) {
    muxc::TextBlock t;
    t.Text(text);
    t.FontSize(12);
    t.Opacity(0.85);
    return t;
}

muxc::NumberBox MakeNumberBox(const wchar_t* header, double minVal, double maxVal, double val, double smallChange, double width) {
    muxc::NumberBox nb;
    if (header != nullptr && header[0] != L'\0') {
        nb.Header(winrt::box_value(header));
    }
    nb.Minimum(minVal);
    nb.Maximum(maxVal);
    nb.Value(std::clamp(val, minVal, maxVal));
    nb.SmallChange(smallChange);
    nb.LargeChange(smallChange * 5.0);
    nb.SpinButtonPlacementMode(muxc::NumberBoxSpinButtonPlacementMode::Compact);
    nb.Width(width);
    return nb;
}

bool GetCheckBoxValue(muxc::CheckBox const& cb) {
    if (auto checked = cb.IsChecked()) {
        return checked.Value();
    }
    return false;
}

int32_t RepeatModeToComboIndex(RepeatMode mode) {
    switch (mode) {
        case RepeatMode::Count: return 0;
        case RepeatMode::Duration: return 1;
        case RepeatMode::UntilStopped: return 2;
    }
    return 0;
}

RepeatMode ComboIndexToRepeatMode(int32_t idx) {
    switch (idx) {
        case 0: return RepeatMode::Count;
        case 1: return RepeatMode::Duration;
        case 2: return RepeatMode::UntilStopped;
        default: return RepeatMode::Count;
    }
}

std::wstring TrimWide(std::wstring_view s) {
    size_t start = 0;
    while (start < s.size() && (s[start] == L' ' || s[start] == L'\t' || s[start] == L'\r' || s[start] == L'\n')) {
        ++start;
    }
    size_t end = s.size();
    while (end > start && (s[end - 1] == L' ' || s[end - 1] == L'\t' || s[end - 1] == L'\r' || s[end - 1] == L'\n')) {
        --end;
    }
    return std::wstring(s.substr(start, end - start));
}

std::wstring EscapePreviewText(const std::wstring& input) {
    std::wstring out;
    out.reserve(std::min<size_t>(input.size(), 36));
    for (wchar_t ch : input) {
        if (out.size() >= 32) {
            out += L"...";
            break;
        }
        if (ch == L'\r') out += L"\\r";
        else if (ch == L'\n') out += L"\\n";
        else if (ch == L'\t') out += L"\\t";
        else out += ch;
    }
    return out;
}

std::wstring FormatCoords(const MacroStep& step) {
    if (!step.usePosition) {
        return L"(cursor)";
    }
    return L"@ (" + std::to_wstring(step.x) + L", " + std::to_wstring(step.y) + L")";
}

std::wstring FormatStepLine(size_t oneBasedIndex, const MacroStep& step) {
    std::wstring line = L"#" + std::to_wstring(oneBasedIndex) + L" ";
    switch (step.type) {
        case MacroStepType::Delay:
            line += L"Delay " + std::to_wstring(step.delayMs) + L" ms";
            return line;
        case MacroStepType::MouseClick:
            line += std::wstring(ToString(step.button)) + L" Click " + FormatCoords(step);
            break;
        case MacroStepType::MouseDown:
            line += std::wstring(ToString(step.button)) + L" Down " + FormatCoords(step);
            break;
        case MacroStepType::MouseUp:
            line += std::wstring(ToString(step.button)) + L" Up " + FormatCoords(step);
            break;
        case MacroStepType::MouseMove:
            line += L"Mouse Move " + FormatCoords(step);
            break;
        case MacroStepType::MouseScroll: {
            std::wstring dir = step.scrollDelta >= 0 ? L"Up" : L"Down";
            line += L"Scroll " + dir + L" (" + std::to_wstring(step.scrollDelta) + L") " + FormatCoords(step);
            break;
        }
        case MacroStepType::KeyPress:
            line += L"Key " + FormatHotkey(HotkeyBinding{ step.vkCode, step.modifiers, false });
            break;
        case MacroStepType::KeyDown:
            line += L"Key Down " + FormatHotkey(HotkeyBinding{ step.vkCode, step.modifiers, false });
            break;
        case MacroStepType::KeyUp:
            line += L"Key Up " + FormatHotkey(HotkeyBinding{ step.vkCode, step.modifiers, false });
            break;
        case MacroStepType::TextType:
            line += L"Type \"" + EscapePreviewText(step.text) + L"\"";
            break;
    }
    if (step.delayMs > 0) {
        line += L"  (+" + std::to_wstring(step.delayMs) + L" ms)";
    }
    return line;
}

int32_t FindCommonKeyIndex(uint32_t vkCode) {
    for (size_t i = 1; i < std::size(kCommonKeys); ++i) {
        if (kCommonKeys[i].vk == vkCode) {
            return static_cast<int32_t>(i);
        }
    }
    return 0;
}

} // namespace

MacroView::MacroView(
    MacroDocument& doc,
    MacroRecordFilters& filters,
    winrt::Microsoft::UI::Dispatching::DispatcherQueue dispatcher,
    std::function<void()> onConfigChanged,
    std::function<void()> onRecordToggle,
    std::function<void()> onPlayToggle)
    : m_doc(doc)
    , m_filters(filters)
    , m_dispatcher(std::move(dispatcher))
    , m_onConfigChanged(std::move(onConfigChanged))
    , m_onRecordToggle(std::move(onRecordToggle))
    , m_onPlayToggle(std::move(onPlayToggle))
    , m_alive(std::make_shared<std::atomic<bool>>(true)) {
    BuildUi();
    SyncFromDocument();
    RefreshSavedMacrosList(m_doc.name);
}

MacroView::~MacroView() {
    if (m_alive) {
        m_alive->store(false);
    }
}

mux::UIElement MacroView::Root() const {
    return m_root;
}

void MacroView::BuildUi() {
    m_root = muxc::ScrollViewer();
    m_root.VerticalScrollBarVisibility(muxc::ScrollBarVisibility::Auto);
    m_root.HorizontalScrollBarVisibility(muxc::ScrollBarVisibility::Disabled);

    muxc::StackPanel mainStack;
    mainStack.Spacing(14);

    BuildActionBarCard(mainStack);
    BuildTimelineCard(mainStack);
    BuildPlaybackCard(mainStack);
    BuildLibraryCard(mainStack);

    m_root.Content(mainStack);
}

void MacroView::BuildActionBarCard(muxc::StackPanel& parent) {
    muxc::StackPanel cardBody;
    cardBody.Spacing(10);

    cardBody.Children().Append(MakeSectionTitle(L"Macro Recorder & Playback"));

    muxc::StackPanel actionRow;
    actionRow.Orientation(muxc::Orientation::Horizontal);
    actionRow.Spacing(8);

    m_recordBtn = muxc::Button();
    m_recordBtn.Content(winrt::box_value(L"Record"));
    m_recordBtn.CornerRadius({ 8, 8, 8, 8 });
    m_recordBtn.Padding({ 14, 7, 14, 7 });
    m_recordBtn.Background(GetThemeBrush(L"StatusRecordingBgBrush", winrt::Windows::UI::ColorHelper::FromArgb(140, 220, 38, 38)));
    m_recordBtn.Foreground(GetThemeBrush(L"StatusRecordingFgBrush", winrt::Windows::UI::ColorHelper::FromArgb(255, 252, 165, 165)));
    m_recordBtn.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    m_recordBtn.Click([this](auto&&, auto&&) {
        if (m_onRecordToggle) m_onRecordToggle();
    });

    m_playBtn = muxc::Button();
    m_playBtn.Content(winrt::box_value(L"Play Macro"));
    TryApplyStyle(m_playBtn, L"BlueAccentButtonStyle");
    m_playBtn.Click([this](auto&&, auto&&) {
        if (m_onPlayToggle) m_onPlayToggle();
    });

    m_clearBtn = muxc::Button();
    m_clearBtn.Content(winrt::box_value(L"Clear"));
    m_clearBtn.CornerRadius({ 8, 8, 8, 8 });
    m_clearBtn.Click([this](auto&&, auto&&) {
        if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) {
            return;
        }
        m_doc.steps.clear();
        RefreshTimelineList(-1);
        UpdateStatusSummary();
        NotifyConfigChanged();
    });

    m_statusText = muxc::TextBlock();
    m_statusText.Text(L"0 steps \u2022 Ready");
    m_statusText.FontSize(13);
    m_statusText.Opacity(0.88);
    m_statusText.Margin({ 8, 0, 0, 0 });
    m_statusText.VerticalAlignment(mux::VerticalAlignment::Center);

    actionRow.Children().Append(m_recordBtn);
    actionRow.Children().Append(m_playBtn);
    actionRow.Children().Append(m_clearBtn);
    actionRow.Children().Append(m_statusText);
    cardBody.Children().Append(actionRow);

    muxc::StackPanel filterRow;
    filterRow.Orientation(muxc::Orientation::Horizontal);
    filterRow.Spacing(8);

    muxc::TextBlock filterLabel = MakeFieldLabel(L"Capture:");
    filterLabel.VerticalAlignment(mux::VerticalAlignment::Center);
    filterRow.Children().Append(filterLabel);

    auto makeFilterCb = [this](const wchar_t* label, bool& target, muxc::CheckBox& outCb) {
        outCb = muxc::CheckBox();
        outCb.Content(winrt::box_value(label));
        outCb.MinWidth(0);
        outCb.Padding({ 4, 0, 4, 0 });
        outCb.IsChecked(target);
        auto onToggle = [this, &target, &outCb](auto&&, auto&&) {
            if (m_updatingUi) return;
            target = GetCheckBoxValue(outCb);
            NotifyConfigChanged();
        };
        outCb.Checked(onToggle);
        outCb.Unchecked(onToggle);
        return outCb;
    };

    filterRow.Children().Append(makeFilterCb(L"Clicks", m_filters.recordClicks, m_filterClicks));
    filterRow.Children().Append(makeFilterCb(L"Scroll", m_filters.recordScroll, m_filterScroll));
    filterRow.Children().Append(makeFilterCb(L"Keys", m_filters.recordKeys, m_filterKeys));
    filterRow.Children().Append(makeFilterCb(L"Moves", m_filters.recordMoves, m_filterMoves));
    filterRow.Children().Append(makeFilterCb(L"Delays", m_filters.recordDelays, m_filterDelays));

    cardBody.Children().Append(filterRow);
    parent.Children().Append(MakeGlassCard(cardBody));
}

void MacroView::BuildTimelineCard(muxc::StackPanel& parent) {
    muxc::StackPanel cardBody;
    cardBody.Spacing(10);

    cardBody.Children().Append(MakeSectionTitle(L"Editable Step Timeline"));

    muxc::Border listBorder;
    listBorder.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(14, 255, 255, 255)));
    listBorder.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(20, 255, 255, 255)));
    listBorder.BorderThickness({ 1, 1, 1, 1 });
    listBorder.CornerRadius({ 8, 8, 8, 8 });

    m_stepList = muxc::ListView();
    m_stepList.Height(165);
    m_stepList.SelectionMode(muxc::ListViewSelectionMode::Single);
    m_stepList.SelectionChanged([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        LoadSelectedStepIntoEditor();
    });

    listBorder.Child(m_stepList);
    cardBody.Children().Append(listBorder);

    // Compact spacing so all 8 buttons fit without clipping
    muxc::StackPanel toolRow;
    toolRow.Orientation(muxc::Orientation::Horizontal);
    toolRow.Spacing(5);

    auto makeToolBtn = [](const wchar_t* text) {
        muxc::Button btn;
        btn.Content(winrt::box_value(text));
        btn.FontSize(12);
        btn.Padding({ 8, 4, 8, 4 });
        btn.CornerRadius({ 6, 6, 6, 6 });
        return btn;
    };

    m_addClickBtn = makeToolBtn(L"+ Click");
    m_addClickBtn.Click([this](auto&&, auto&&) {
        MacroStep step;
        step.type = MacroStepType::MouseClick;
        step.delayMs = 0;
        step.x = 500;
        step.y = 500;
        step.usePosition = true;
        step.button = MouseButton::Left;
        InsertStepAfterSelection(std::move(step));
    });

    m_addKeyBtn = makeToolBtn(L"+ Key");
    m_addKeyBtn.Click([this](auto&&, auto&&) {
        MacroStep step;
        step.type = MacroStepType::KeyPress;
        step.delayMs = 0;
        step.vkCode = 'A';
        step.modifiers = 0;
        InsertStepAfterSelection(std::move(step));
    });

    m_addTextBtn = makeToolBtn(L"+ Text");
    m_addTextBtn.Click([this](auto&&, auto&&) {
        MacroStep step;
        step.type = MacroStepType::TextType;
        step.delayMs = 0;
        step.text = L"Hello";
        InsertStepAfterSelection(std::move(step));
    });

    m_addDelayBtn = makeToolBtn(L"+ Delay");
    m_addDelayBtn.Click([this](auto&&, auto&&) {
        MacroStep step;
        step.type = MacroStepType::Delay;
        step.delayMs = 100;
        InsertStepAfterSelection(std::move(step));
    });

    m_dupBtn = makeToolBtn(L"Copy");
    m_dupBtn.Click([this](auto&&, auto&&) {
        if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) return;
        int32_t sel = m_stepList.SelectedIndex();
        if (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
            MacroStep copy = m_doc.steps[static_cast<size_t>(sel)];
            InsertStepAfterSelection(std::move(copy));
        }
    });

    m_upBtn = makeToolBtn(L"Up");
    m_upBtn.Click([this](auto&&, auto&&) {
        if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) return;
        int32_t sel = m_stepList.SelectedIndex();
        if (sel > 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
            std::swap(m_doc.steps[static_cast<size_t>(sel)], m_doc.steps[static_cast<size_t>(sel - 1)]);
            RefreshTimelineList(sel - 1);
            NotifyConfigChanged();
        }
    });

    m_downBtn = makeToolBtn(L"Down");
    m_downBtn.Click([this](auto&&, auto&&) {
        if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) return;
        int32_t sel = m_stepList.SelectedIndex();
        if (sel >= 0 && static_cast<size_t>(sel + 1) < m_doc.steps.size()) {
            std::swap(m_doc.steps[static_cast<size_t>(sel)], m_doc.steps[static_cast<size_t>(sel + 1)]);
            RefreshTimelineList(sel + 1);
            NotifyConfigChanged();
        }
    });

    m_delBtn = makeToolBtn(L"Delete");
    m_delBtn.Click([this](auto&&, auto&&) {
        if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) return;
        int32_t sel = m_stepList.SelectedIndex();
        if (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
            m_doc.steps.erase(m_doc.steps.begin() + sel);
            int32_t nextSel = m_doc.steps.empty()
                ? -1
                : std::min(sel, static_cast<int32_t>(m_doc.steps.size()) - 1);
            RefreshTimelineList(nextSel);
            UpdateStatusSummary();
            NotifyConfigChanged();
        }
    });

    toolRow.Children().Append(m_addClickBtn);
    toolRow.Children().Append(m_addKeyBtn);
    toolRow.Children().Append(m_addTextBtn);
    toolRow.Children().Append(m_addDelayBtn);
    toolRow.Children().Append(m_dupBtn);
    toolRow.Children().Append(m_upBtn);
    toolRow.Children().Append(m_downBtn);
    toolRow.Children().Append(m_delBtn);
    cardBody.Children().Append(toolRow);

    m_editorPanel = muxc::Border();
    m_editorPanel.Background(GetThemeBrush(L"GlassCardSubtleBrush", winrt::Windows::UI::ColorHelper::FromArgb(69, 18, 42, 78)));
    m_editorPanel.BorderBrush(GetThemeBrush(L"GlassCardBorderBrush", winrt::Windows::UI::ColorHelper::FromArgb(64, 104, 184, 255)));
    m_editorPanel.BorderThickness({ 1, 1, 1, 1 });
    m_editorPanel.CornerRadius({ 10, 10, 10, 10 });
    m_editorPanel.Padding({ 12, 10, 12, 10 });
    TryApplyStyle(m_editorPanel, L"SubtleCardStyle");

    muxc::StackPanel editorStack;
    editorStack.Spacing(10);

    m_editorHeader = muxc::TextBlock();
    m_editorHeader.Text(L"Step Editor — Select a step above to edit");
    m_editorHeader.FontSize(12);
    m_editorHeader.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    m_editorHeader.Opacity(0.9);
    editorStack.Children().Append(m_editorHeader);

    muxc::StackPanel row1;
    row1.Orientation(muxc::Orientation::Horizontal);
    row1.Spacing(10);

    m_stepTypeCombo = muxc::ComboBox();
    m_stepTypeCombo.Header(winrt::box_value(L"Step Type"));
    m_stepTypeCombo.Width(150);
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Delay"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Mouse Click"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Mouse Down"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Mouse Up"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Mouse Move"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Mouse Scroll"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Key Press"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Key Down"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Key Up"));
    m_stepTypeCombo.Items().Append(winrt::box_value(L"Text Type"));
    m_stepTypeCombo.SelectedIndex(0);
    m_stepTypeCombo.SelectionChanged([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        int32_t idx = m_stepTypeCombo.SelectedIndex();
        if (idx >= 0 && idx <= 9) {
            UpdateEditorVisibilityForType(static_cast<MacroStepType>(idx));
        }
    });

    m_stepDelayBox = MakeNumberBox(L"Delay (ms)", 0.0, 3600000.0, 50.0, 10.0, 130.0);

    m_stepButtonCombo = muxc::ComboBox();
    m_stepButtonCombo.Header(winrt::box_value(L"Mouse Button"));
    m_stepButtonCombo.Width(140);
    m_stepButtonCombo.Items().Append(winrt::box_value(L"Left"));
    m_stepButtonCombo.Items().Append(winrt::box_value(L"Right"));
    m_stepButtonCombo.Items().Append(winrt::box_value(L"Middle"));
    m_stepButtonCombo.Items().Append(winrt::box_value(L"X1 (Back)"));
    m_stepButtonCombo.Items().Append(winrt::box_value(L"X2 (Forward)"));
    m_stepButtonCombo.SelectedIndex(0);

    m_stepScrollBox = MakeNumberBox(L"Scroll Delta", -12000.0, 12000.0, 120.0, 120.0, 130.0);

    row1.Children().Append(m_stepTypeCombo);
    row1.Children().Append(m_stepDelayBox);
    row1.Children().Append(m_stepButtonCombo);
    row1.Children().Append(m_stepScrollBox);
    editorStack.Children().Append(row1);

    m_xyRow = muxc::StackPanel();
    m_xyRow.Orientation(muxc::Orientation::Horizontal);
    m_xyRow.Spacing(10);

    m_stepXBox = MakeNumberBox(L"X", -32768.0, 32768.0, 0.0, 1.0, 120.0);
    m_stepYBox = MakeNumberBox(L"Y", -32768.0, 32768.0, 0.0, 1.0, 120.0);

    m_repickBtn = muxc::Button();
    m_repickBtn.Content(winrt::box_value(L"Re-Pick XY"));
    m_repickBtn.VerticalAlignment(mux::VerticalAlignment::Bottom);
    m_repickBtn.CornerRadius({ 8, 8, 8, 8 });
    m_repickBtn.Click([this](auto&&, auto&&) {
        int32_t targetIdx = m_stepList.SelectedIndex();
        auto alive = m_alive;
        PointPickerOverlay::PickPointAsync([this, alive, targetIdx](std::optional<std::pair<int32_t, int32_t>> pt) {
            if (!pt.has_value() || !m_dispatcher) return;
            m_dispatcher.TryEnqueue([this, alive, targetIdx, pt]() {
                if (!alive || !alive->load()) return;
                m_updatingUi = true;
                m_stepXBox.Value(static_cast<double>(pt->first));
                m_stepYBox.Value(static_cast<double>(pt->second));
                m_updatingUi = false;

                if (targetIdx >= 0 && static_cast<size_t>(targetIdx) < m_doc.steps.size()
                    && m_currentState != EngineState::Recording
                    && m_currentState != EngineState::PlayingMacro) {
                    auto& st = m_doc.steps[static_cast<size_t>(targetIdx)];
                    st.x = pt->first;
                    st.y = pt->second;
                    st.usePosition = true;
                    m_stepList.Items().SetAt(
                        static_cast<uint32_t>(targetIdx),
                        winrt::box_value(FormatStepLine(static_cast<size_t>(targetIdx) + 1, st)));
                    NotifyConfigChanged();
                }
            });
        });
    });

    m_xyRow.Children().Append(m_stepXBox);
    m_xyRow.Children().Append(m_stepYBox);
    m_xyRow.Children().Append(m_repickBtn);
    editorStack.Children().Append(m_xyRow);

    m_keyRow = muxc::StackPanel();
    m_keyRow.Orientation(muxc::Orientation::Horizontal);
    m_keyRow.Spacing(10);

    m_stepCommonKeyCombo = muxc::ComboBox();
    m_stepCommonKeyCombo.Header(winrt::box_value(L"Key"));
    m_stepCommonKeyCombo.Width(130);
    for (const auto& entry : kCommonKeys) {
        m_stepCommonKeyCombo.Items().Append(winrt::box_value(entry.label));
    }
    m_stepCommonKeyCombo.SelectedIndex(0);
    m_stepCommonKeyCombo.SelectionChanged([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        int32_t idx = m_stepCommonKeyCombo.SelectedIndex();
        if (idx > 0 && static_cast<size_t>(idx) < std::size(kCommonKeys)) {
            m_updatingUi = true;
            m_stepVkBox.Value(static_cast<double>(kCommonKeys[idx].vk));
            m_updatingUi = false;
        }
    });

    m_stepVkBox = MakeNumberBox(L"Key VK", 0.0, 255.0, 0.0, 1.0, 110.0);
    m_stepVkBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        uint32_t vk = static_cast<uint32_t>(std::clamp(static_cast<int32_t>(std::lround(args.NewValue())), 0, 255));
        m_updatingUi = true;
        m_stepCommonKeyCombo.SelectedIndex(FindCommonKeyIndex(vk));
        m_updatingUi = false;
    });

    muxc::StackPanel modStack;
    modStack.Orientation(muxc::Orientation::Horizontal);
    modStack.Spacing(10);
    modStack.VerticalAlignment(mux::VerticalAlignment::Bottom);

    m_modCtrl = muxc::CheckBox();
    m_modCtrl.Content(winrt::box_value(L"Ctrl"));
    m_modCtrl.MinWidth(0);

    m_modAlt = muxc::CheckBox();
    m_modAlt.Content(winrt::box_value(L"Alt"));
    m_modAlt.MinWidth(0);

    m_modShift = muxc::CheckBox();
    m_modShift.Content(winrt::box_value(L"Shift"));
    m_modShift.MinWidth(0);

    modStack.Children().Append(m_modCtrl);
    modStack.Children().Append(m_modAlt);
    modStack.Children().Append(m_modShift);

    m_keyRow.Children().Append(m_stepCommonKeyCombo);
    m_keyRow.Children().Append(m_stepVkBox);
    m_keyRow.Children().Append(modStack);
    editorStack.Children().Append(m_keyRow);

    muxc::StackPanel row4;
    row4.Orientation(muxc::Orientation::Horizontal);
    row4.Spacing(10);

    m_stepTextBox = muxc::TextBox();
    m_stepTextBox.Header(winrt::box_value(L"Text"));
    m_stepTextBox.PlaceholderText(L"Text to type...");
    m_stepTextBox.Width(320);

    m_applyStepBtn = muxc::Button();
    m_applyStepBtn.Content(winrt::box_value(L"Apply Changes"));
    m_applyStepBtn.VerticalAlignment(mux::VerticalAlignment::Bottom);
    TryApplyStyle(m_applyStepBtn, L"BlueAccentButtonStyle");
    m_applyStepBtn.Click([this](auto&&, auto&&) {
        ApplyEditorToSelectedStep();
    });

    row4.Children().Append(m_stepTextBox);
    row4.Children().Append(m_applyStepBtn);
    editorStack.Children().Append(row4);

    m_editorPanel.Child(editorStack);
    cardBody.Children().Append(m_editorPanel);
    parent.Children().Append(MakeGlassCard(cardBody));
}

void MacroView::BuildPlaybackCard(muxc::StackPanel& parent) {
    muxc::StackPanel cardBody;
    cardBody.Spacing(12);

    cardBody.Children().Append(MakeSectionTitle(L"Playback Controls & Natural Pacing"));

    muxc::StackPanel speedRow;
    speedRow.Orientation(muxc::Orientation::Horizontal);
    speedRow.Spacing(8);

    muxc::TextBlock speedLbl = MakeFieldLabel(L"Speed:");
    speedLbl.VerticalAlignment(mux::VerticalAlignment::Center);
    speedRow.Children().Append(speedLbl);

    constexpr std::pair<const wchar_t*, double> kSpeedPresets[] = {
        { L"0.25x", 0.25 },
        { L"0.5x", 0.5 },
        { L"1x", 1.0 },
        { L"2x", 2.0 },
        { L"4x", 4.0 }
    };
    for (const auto& [label, mult] : kSpeedPresets) {
        muxc::Button btn;
        btn.Content(winrt::box_value(label));
        btn.Padding({ 10, 5, 10, 5 });
        btn.CornerRadius({ 6, 6, 6, 6 });
        btn.Click([this, mult](auto&&, auto&&) {
            m_doc.playback.speedMultiplier = mult;
            m_updatingUi = true;
            m_speedBox.Value(mult);
            m_updatingUi = false;
            NotifyConfigChanged();
        });
        speedRow.Children().Append(btn);
    }

    m_speedBox = MakeNumberBox(nullptr, 0.1, 10.0, m_doc.playback.speedMultiplier, 0.25, 120.0);
    m_speedBox.VerticalAlignment(mux::VerticalAlignment::Center);
    m_speedBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        m_doc.playback.speedMultiplier = std::clamp(args.NewValue(), 0.1, 10.0);
        NotifyConfigChanged();
    });
    speedRow.Children().Append(m_speedBox);
    cardBody.Children().Append(speedRow);

    muxc::StackPanel repeatRow;
    repeatRow.Orientation(muxc::Orientation::Horizontal);
    repeatRow.Spacing(12);

    m_repeatModeCombo = muxc::ComboBox();
    m_repeatModeCombo.Header(winrt::box_value(L"Repeat Mode"));
    m_repeatModeCombo.Width(180);
    m_repeatModeCombo.Items().Append(winrt::box_value(L"Loop N Times"));
    m_repeatModeCombo.Items().Append(winrt::box_value(L"Timed Duration (s)"));
    m_repeatModeCombo.Items().Append(winrt::box_value(L"Until Stopped"));
    m_repeatModeCombo.SelectedIndex(RepeatModeToComboIndex(m_doc.playback.repeatMode));
    m_repeatModeCombo.SelectionChanged([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        int32_t idx = m_repeatModeCombo.SelectedIndex();
        if (idx >= 0) {
            m_doc.playback.repeatMode = ComboIndexToRepeatMode(idx);
            UpdateRepeatModeEnabledState();
            NotifyConfigChanged();
        }
    });

    m_loopCountBox = MakeNumberBox(L"Loop Count", 1.0, 1000000.0, static_cast<double>(m_doc.playback.loopCount), 1.0, 140.0);
    m_loopCountBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        m_doc.playback.loopCount = std::clamp(static_cast<int32_t>(std::lround(args.NewValue())), 1, 1000000);
        NotifyConfigChanged();
    });

    m_durationBox = MakeNumberBox(L"Duration (s)", 0.5, 86400.0, m_doc.playback.repeatDurationSec, 5.0, 140.0);
    m_durationBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        m_doc.playback.repeatDurationSec = std::clamp(args.NewValue(), 0.5, 86400.0);
        NotifyConfigChanged();
    });

    repeatRow.Children().Append(m_repeatModeCombo);
    repeatRow.Children().Append(m_loopCountBox);
    repeatRow.Children().Append(m_durationBox);
    cardBody.Children().Append(repeatRow);

    muxc::Expander pacingExp;
    pacingExp.Header(winrt::box_value(L"Macro Natural Pacing"));
    pacingExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
    pacingExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
    pacingExp.IsExpanded(false);

    muxc::StackPanel pacingBody;
    pacingBody.Spacing(10);

    muxc::StackPanel pacingRow1;
    pacingRow1.Orientation(muxc::Orientation::Horizontal);
    pacingRow1.Spacing(16);

    m_pacingEnable = muxc::ToggleSwitch();
    m_pacingEnable.Header(winrt::box_value(L"Enable Natural Pacing"));
    m_pacingEnable.IsOn(m_doc.playback.pacing.enabled);
    m_pacingEnable.Toggled([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        m_doc.playback.pacing.enabled = m_pacingEnable.IsOn();
        NotifyConfigChanged();
    });

    m_pacingJitterBox = MakeNumberBox(L"Jitter (%)", 0.0, 50.0, m_doc.playback.pacing.jitterPercent, 1.0, 130.0);
    m_pacingJitterBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        m_doc.playback.pacing.jitterPercent = std::clamp(args.NewValue(), 0.0, 50.0);
        NotifyConfigChanged();
    });

    m_pacingHoldMinBox = MakeNumberBox(L"Hold Min (ms)", 1.0, 2000.0, static_cast<double>(m_doc.playback.pacing.holdMinMs), 2.0, 130.0);
    m_pacingHoldMinBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        int32_t v = std::clamp(static_cast<int32_t>(std::lround(args.NewValue())), 1, 2000);
        m_doc.playback.pacing.holdMinMs = v;
        if (m_doc.playback.pacing.holdMaxMs < v) {
            m_doc.playback.pacing.holdMaxMs = v;
            m_updatingUi = true;
            m_pacingHoldMaxBox.Value(static_cast<double>(v));
            m_updatingUi = false;
        }
        NotifyConfigChanged();
    });

    m_pacingHoldMaxBox = MakeNumberBox(L"Hold Max (ms)", 1.0, 2000.0, static_cast<double>(m_doc.playback.pacing.holdMaxMs), 2.0, 130.0);
    m_pacingHoldMaxBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        int32_t v = std::clamp(static_cast<int32_t>(std::lround(args.NewValue())), 1, 2000);
        m_doc.playback.pacing.holdMaxMs = v;
        if (m_doc.playback.pacing.holdMinMs > v) {
            m_doc.playback.pacing.holdMinMs = v;
            m_updatingUi = true;
            m_pacingHoldMinBox.Value(static_cast<double>(v));
            m_updatingUi = false;
        }
        NotifyConfigChanged();
    });

    pacingRow1.Children().Append(m_pacingEnable);
    pacingRow1.Children().Append(m_pacingJitterBox);
    pacingRow1.Children().Append(m_pacingHoldMinBox);
    pacingRow1.Children().Append(m_pacingHoldMaxBox);

    muxc::StackPanel pacingRow2;
    pacingRow2.Orientation(muxc::Orientation::Horizontal);
    pacingRow2.Spacing(16);

    m_pacingDriftEnable = muxc::ToggleSwitch();
    m_pacingDriftEnable.Header(winrt::box_value(L"Coordinate Drift"));
    m_pacingDriftEnable.IsOn(m_doc.playback.pacing.driftEnabled);
    m_pacingDriftEnable.Toggled([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        m_doc.playback.pacing.driftEnabled = m_pacingDriftEnable.IsOn();
        NotifyConfigChanged();
    });

    m_pacingDriftRadiusBox = MakeNumberBox(L"Drift Radius (px)", 1.0, 3.0, static_cast<double>(m_doc.playback.pacing.driftRadiusPx), 1.0, 140.0);
    m_pacingDriftRadiusBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
        if (m_updatingUi || std::isnan(args.NewValue())) return;
        m_doc.playback.pacing.driftRadiusPx = std::clamp(static_cast<int32_t>(std::lround(args.NewValue())), 1, 3);
        NotifyConfigChanged();
    });

    pacingRow2.Children().Append(m_pacingDriftEnable);
    pacingRow2.Children().Append(m_pacingDriftRadiusBox);

    pacingBody.Children().Append(pacingRow1);
    pacingBody.Children().Append(pacingRow2);
    pacingExp.Content(pacingBody);
    cardBody.Children().Append(pacingExp);

    parent.Children().Append(MakeGlassCard(cardBody));
}

void MacroView::BuildLibraryCard(muxc::StackPanel& parent) {
    muxc::StackPanel cardBody;
    cardBody.Spacing(10);

    cardBody.Children().Append(MakeSectionTitle(L"Macro Library (%APPDATA%)"));

    muxc::StackPanel row1;
    row1.Orientation(muxc::Orientation::Horizontal);
    row1.Spacing(8);

    m_macroNameBox = muxc::TextBox();
    m_macroNameBox.PlaceholderText(L"Macro name...");
    m_macroNameBox.Width(200);
    m_macroNameBox.TextChanged([this](auto&&, auto&&) {
        if (m_updatingUi) return;
        std::wstring trimmed = TrimWide(m_macroNameBox.Text().c_str());
        if (!trimmed.empty()) {
            m_doc.name = trimmed;
        }
    });

    muxc::Button saveBtn;
    saveBtn.Content(winrt::box_value(L"Save"));
    TryApplyStyle(saveBtn, L"BlueAccentButtonStyle");
    saveBtn.Click([this](auto&&, auto&&) {
        std::wstring name = TrimWide(m_macroNameBox.Text().c_str());
        if (name.empty()) {
            m_libraryStatusText.Text(L"Enter a macro name before saving.");
            return;
        }
        m_doc.name = name;
        if (JsonStorage::SaveMacro(m_doc)) {
            RefreshSavedMacrosList(name);
            m_libraryStatusText.Text(L"Saved \"" + name + L"\" (" + std::to_wstring(m_doc.steps.size()) + L" steps).");
            NotifyConfigChanged();
        } else {
            m_libraryStatusText.Text(L"Failed to save \"" + name + L"\" (invalid name or disk error).");
        }
    });

    m_savedMacrosCombo = muxc::ComboBox();
    m_savedMacrosCombo.PlaceholderText(L"Saved macros");
    m_savedMacrosCombo.Width(200);

    muxc::Button loadBtn;
    loadBtn.Content(winrt::box_value(L"Load"));
    loadBtn.CornerRadius({ 8, 8, 8, 8 });
    loadBtn.Click([this](auto&&, auto&&) {
        if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) {
            m_libraryStatusText.Text(L"Stop recording/playback before loading a macro.");
            return;
        }
        if (auto sel = m_savedMacrosCombo.SelectedItem().try_as<winrt::hstring>()) {
            std::wstring name = sel->c_str();
            MacroDocument loaded;
            if (JsonStorage::LoadMacro(name, loaded)) {
                m_doc = std::move(loaded);
                SyncFromDocument();
                m_libraryStatusText.Text(L"Loaded \"" + m_doc.name + L"\" (" + std::to_wstring(m_doc.steps.size()) + L" steps).");
                NotifyConfigChanged();
            } else {
                m_libraryStatusText.Text(L"Failed to load \"" + name + L"\".");
            }
        } else {
            m_libraryStatusText.Text(L"Select a saved macro to load.");
        }
    });

    muxc::Button deleteBtn;
    deleteBtn.Content(winrt::box_value(L"Delete"));
    deleteBtn.CornerRadius({ 8, 8, 8, 8 });
    deleteBtn.Click([this](auto&&, auto&&) {
        if (auto sel = m_savedMacrosCombo.SelectedItem().try_as<winrt::hstring>()) {
            std::wstring name = sel->c_str();
            if (JsonStorage::DeleteMacro(name)) {
                RefreshSavedMacrosList();
                m_libraryStatusText.Text(L"Deleted \"" + name + L"\".");
            } else {
                m_libraryStatusText.Text(L"Failed to delete \"" + name + L"\".");
            }
        } else {
            m_libraryStatusText.Text(L"Select a saved macro to delete.");
        }
    });

    muxc::Button refreshBtn;
    refreshBtn.Content(winrt::box_value(L"Refresh"));
    refreshBtn.CornerRadius({ 8, 8, 8, 8 });
    refreshBtn.Click([this](auto&&, auto&&) {
        std::wstring current;
        if (auto sel = m_savedMacrosCombo.SelectedItem().try_as<winrt::hstring>()) {
            current = sel->c_str();
        }
        RefreshSavedMacrosList(current);
        m_libraryStatusText.Text(L"Found " + std::to_wstring(m_savedMacrosCombo.Items().Size()) + L" saved macro(s).");
    });

    row1.Children().Append(m_macroNameBox);
    row1.Children().Append(saveBtn);
    row1.Children().Append(m_savedMacrosCombo);
    row1.Children().Append(loadBtn);
    row1.Children().Append(deleteBtn);
    row1.Children().Append(refreshBtn);
    cardBody.Children().Append(row1);

    m_libraryStatusText = muxc::TextBlock();
    m_libraryStatusText.Text(L"Macros are stored in %APPDATA%\\BluePulse\\macros.");
    m_libraryStatusText.FontSize(12);
    m_libraryStatusText.Opacity(0.8);
    cardBody.Children().Append(m_libraryStatusText);

    parent.Children().Append(MakeGlassCard(cardBody));
}

void MacroView::SyncFromDocument() {
    m_updatingUi = true;

    m_filterClicks.IsChecked(m_filters.recordClicks);
    m_filterScroll.IsChecked(m_filters.recordScroll);
    m_filterKeys.IsChecked(m_filters.recordKeys);
    m_filterMoves.IsChecked(m_filters.recordMoves);
    m_filterDelays.IsChecked(m_filters.recordDelays);

    m_speedBox.Value(std::clamp(m_doc.playback.speedMultiplier, 0.1, 10.0));
    m_repeatModeCombo.SelectedIndex(RepeatModeToComboIndex(m_doc.playback.repeatMode));
    m_loopCountBox.Value(static_cast<double>(std::clamp(m_doc.playback.loopCount, 1, 1000000)));
    m_durationBox.Value(std::clamp(m_doc.playback.repeatDurationSec, 0.5, 86400.0));

    m_pacingEnable.IsOn(m_doc.playback.pacing.enabled);
    m_pacingJitterBox.Value(std::clamp(m_doc.playback.pacing.jitterPercent, 0.0, 50.0));
    m_pacingHoldMinBox.Value(static_cast<double>(std::clamp(m_doc.playback.pacing.holdMinMs, 1, 2000)));
    m_pacingHoldMaxBox.Value(static_cast<double>(std::clamp(m_doc.playback.pacing.holdMaxMs, 1, 2000)));
    m_pacingDriftEnable.IsOn(m_doc.playback.pacing.driftEnabled);
    m_pacingDriftRadiusBox.Value(static_cast<double>(std::clamp(m_doc.playback.pacing.driftRadiusPx, 1, 3)));

    m_macroNameBox.Text(m_doc.name);

    m_updatingUi = false;

    UpdateRepeatModeEnabledState();
    int32_t prevSel = m_stepList.SelectedIndex();
    int32_t nextSel = m_doc.steps.empty()
        ? -1
        : std::clamp(prevSel >= 0 ? prevSel : 0, 0, static_cast<int32_t>(m_doc.steps.size()) - 1);
    RefreshTimelineList(nextSel);
    UpdateStatusSummary();
}

void MacroView::AppendRecordedStep(const MacroStep& step) {
    // MainWindow appends to m_doc.steps before calling AppendRecordedStep.
    size_t oneBasedIdx = m_doc.steps.empty() ? (static_cast<size_t>(m_stepList.Items().Size()) + 1) : m_doc.steps.size();
    auto item = winrt::box_value(FormatStepLine(oneBasedIdx, step));
    m_stepList.Items().Append(item);
    m_stepList.ScrollIntoView(item);
    UpdateStatusSummary();
}

void MacroView::UpdateLiveStats(const LiveStats& stats) {
    m_currentState = stats.state;
    m_lastStats = stats;

    const bool isRecording = (stats.state == EngineState::Recording);
    const bool isPlaying = (stats.state == EngineState::PlayingMacro);
    const bool busy = isRecording || isPlaying;

    m_recordBtn.Content(winrt::box_value(isRecording ? L"Stop Recording" : L"Record"));
    m_recordBtn.IsEnabled(!isPlaying);

    m_playBtn.Content(winrt::box_value(isPlaying ? L"Stop Playback" : L"Play Macro"));
    m_playBtn.IsEnabled(!isRecording);

    m_clearBtn.IsEnabled(!busy);
    m_addClickBtn.IsEnabled(!busy);
    m_addKeyBtn.IsEnabled(!busy);
    m_addTextBtn.IsEnabled(!busy);
    m_addDelayBtn.IsEnabled(!busy);
    m_dupBtn.IsEnabled(!busy);
    m_upBtn.IsEnabled(!busy);
    m_downBtn.IsEnabled(!busy);
    m_delBtn.IsEnabled(!busy);
    m_applyStepBtn.IsEnabled(!busy && m_stepList.SelectedIndex() >= 0);

    if (isPlaying && stats.currentMacroStep >= 0 && stats.currentMacroStep < static_cast<int32_t>(m_stepList.Items().Size())) {
        m_updatingUi = true;
        m_stepList.SelectedIndex(stats.currentMacroStep);
        m_stepList.ScrollIntoView(m_stepList.Items().GetAt(static_cast<uint32_t>(stats.currentMacroStep)));
        m_updatingUi = false;
    }

    UpdateStatusSummary();
}

void MacroView::RefreshTimelineList(int32_t selectIndex) {
    m_updatingUi = true;
    m_stepList.Items().Clear();
    for (size_t i = 0; i < m_doc.steps.size(); ++i) {
        m_stepList.Items().Append(winrt::box_value(FormatStepLine(i + 1, m_doc.steps[i])));
    }
    if (selectIndex >= 0 && static_cast<size_t>(selectIndex) < m_doc.steps.size()) {
        m_stepList.SelectedIndex(selectIndex);
    } else {
        m_stepList.SelectedIndex(-1);
    }
    m_updatingUi = false;
    LoadSelectedStepIntoEditor();
}

void MacroView::LoadSelectedStepIntoEditor() {
    int32_t sel = m_stepList.SelectedIndex();
    bool hasSel = sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size();
    bool busy = (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro);

    m_editorPanel.Opacity(hasSel ? 1.0 : 0.65);
    m_stepTypeCombo.IsEnabled(hasSel);
    m_stepDelayBox.IsEnabled(hasSel);
    m_stepXBox.IsEnabled(hasSel);
    m_stepYBox.IsEnabled(hasSel);
    m_repickBtn.IsEnabled(hasSel);
    m_stepButtonCombo.IsEnabled(hasSel);
    m_stepScrollBox.IsEnabled(hasSel);
    m_stepCommonKeyCombo.IsEnabled(hasSel);
    m_stepVkBox.IsEnabled(hasSel);
    m_modCtrl.IsEnabled(hasSel);
    m_modAlt.IsEnabled(hasSel);
    m_modShift.IsEnabled(hasSel);
    m_stepTextBox.IsEnabled(hasSel);
    m_applyStepBtn.IsEnabled(hasSel && !busy);

    if (!hasSel) {
        m_editorHeader.Text(L"Step Editor \u2014 Select a step above to edit");
        UpdateEditorVisibilityForType(MacroStepType::Delay);
        return;
    }

    const MacroStep& st = m_doc.steps[static_cast<size_t>(sel)];
    m_editorHeader.Text(L"Step Editor \u2014 Editing #" + std::to_wstring(sel + 1));

    m_updatingUi = true;
    m_stepTypeCombo.SelectedIndex(std::clamp(static_cast<int32_t>(st.type), 0, 9));
    m_stepDelayBox.Value(static_cast<double>(std::max<int32_t>(0, st.delayMs)));
    m_stepXBox.Value(static_cast<double>(st.x));
    m_stepYBox.Value(static_cast<double>(st.y));
    m_stepButtonCombo.SelectedIndex(std::clamp(static_cast<int32_t>(st.button), 0, 4));
    m_stepScrollBox.Value(static_cast<double>(st.scrollDelta));
    m_stepVkBox.Value(static_cast<double>(std::min<uint32_t>(st.vkCode, 255)));
    m_stepCommonKeyCombo.SelectedIndex(FindCommonKeyIndex(st.vkCode));
    m_modCtrl.IsChecked((st.modifiers & 1u) != 0);
    m_modAlt.IsChecked((st.modifiers & 2u) != 0);
    m_modShift.IsChecked((st.modifiers & 4u) != 0);
    m_stepTextBox.Text(st.text);
    m_updatingUi = false;

    UpdateEditorVisibilityForType(st.type);
}

void MacroView::UpdateEditorVisibilityForType(MacroStepType type) {
    bool isMousePos = (type == MacroStepType::MouseClick || type == MacroStepType::MouseDown
        || type == MacroStepType::MouseUp || type == MacroStepType::MouseMove
        || type == MacroStepType::MouseScroll);
    bool isMouseBtn = (type == MacroStepType::MouseClick || type == MacroStepType::MouseDown
        || type == MacroStepType::MouseUp);
    bool isScroll = (type == MacroStepType::MouseScroll);
    bool isKey = (type == MacroStepType::KeyPress || type == MacroStepType::KeyDown
        || type == MacroStepType::KeyUp);
    bool isText = (type == MacroStepType::TextType);

    m_xyRow.Visibility(isMousePos ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_stepButtonCombo.Visibility(isMouseBtn ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_stepScrollBox.Visibility(isScroll ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_keyRow.Visibility(isKey ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_stepTextBox.Visibility(isText ? mux::Visibility::Visible : mux::Visibility::Collapsed);
}

void MacroView::ApplyEditorToSelectedStep() {
    if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) {
        return;
    }
    int32_t sel = m_stepList.SelectedIndex();
    if (sel < 0 || static_cast<size_t>(sel) >= m_doc.steps.size()) {
        return;
    }

    MacroStep& st = m_doc.steps[static_cast<size_t>(sel)];
    int32_t typeIdx = std::clamp(m_stepTypeCombo.SelectedIndex(), 0, 9);
    st.type = static_cast<MacroStepType>(typeIdx);

    if (!std::isnan(m_stepDelayBox.Value())) {
        st.delayMs = std::clamp(static_cast<int32_t>(std::lround(m_stepDelayBox.Value())), 0, 3600000);
    }
    if (!std::isnan(m_stepXBox.Value())) {
        st.x = std::clamp(static_cast<int32_t>(std::lround(m_stepXBox.Value())), -32768, 32768);
    }
    if (!std::isnan(m_stepYBox.Value())) {
        st.y = std::clamp(static_cast<int32_t>(std::lround(m_stepYBox.Value())), -32768, 32768);
    }
    st.usePosition = true;
    st.button = static_cast<MouseButton>(std::clamp(m_stepButtonCombo.SelectedIndex(), 0, 4));
    if (!std::isnan(m_stepScrollBox.Value())) {
        st.scrollDelta = std::clamp(static_cast<int32_t>(std::lround(m_stepScrollBox.Value())), -12000, 12000);
    }
    if (!std::isnan(m_stepVkBox.Value())) {
        st.vkCode = static_cast<uint32_t>(std::clamp(static_cast<int32_t>(std::lround(m_stepVkBox.Value())), 0, 255));
    }

    uint32_t mods = 0;
    if (GetCheckBoxValue(m_modCtrl)) mods |= 1u;
    if (GetCheckBoxValue(m_modAlt)) mods |= 2u;
    if (GetCheckBoxValue(m_modShift)) mods |= 4u;
    st.modifiers = mods;

    st.text = m_stepTextBox.Text().c_str();

    m_stepList.Items().SetAt(
        static_cast<uint32_t>(sel),
        winrt::box_value(FormatStepLine(static_cast<size_t>(sel) + 1, st)));
    NotifyConfigChanged();
}

void MacroView::InsertStepAfterSelection(MacroStep step) {
    if (m_currentState == EngineState::Recording || m_currentState == EngineState::PlayingMacro) {
        return;
    }
    int32_t sel = m_stepList.SelectedIndex();
    size_t insertPos = m_doc.steps.size();
    if (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
        insertPos = static_cast<size_t>(sel) + 1;
    }
    m_doc.steps.insert(m_doc.steps.begin() + static_cast<std::ptrdiff_t>(insertPos), std::move(step));
    RefreshTimelineList(static_cast<int32_t>(insertPos));
    UpdateStatusSummary();
    NotifyConfigChanged();
}

void MacroView::RefreshSavedMacrosList(const std::wstring& selectName) {
    m_savedMacrosCombo.Items().Clear();
    auto names = JsonStorage::ListMacros();
    int32_t matchIdx = -1;
    for (size_t i = 0; i < names.size(); ++i) {
        m_savedMacrosCombo.Items().Append(winrt::box_value(names[i]));
        if (!selectName.empty() && names[i] == selectName) {
            matchIdx = static_cast<int32_t>(i);
        }
    }
    if (matchIdx >= 0) {
        m_savedMacrosCombo.SelectedIndex(matchIdx);
    }
}

void MacroView::UpdateStatusSummary() {
    size_t count = m_doc.steps.size();
    std::wstring prefix = std::to_wstring(count) + (count == 1 ? L" step" : L" steps");

    if (m_currentState == EngineState::Recording) {
        m_statusText.Text(prefix + L" \u2022 Recording...");
    } else if (m_currentState == EngineState::PlayingMacro) {
        int32_t cur = m_lastStats.currentMacroStep >= 0 ? (m_lastStats.currentMacroStep + 1) : 0;
        int32_t tot = m_lastStats.totalMacroSteps > 0 ? m_lastStats.totalMacroSteps : static_cast<int32_t>(count);
        std::wstring s = L"Step " + std::to_wstring(cur) + L"/" + std::to_wstring(tot);
        if (m_lastStats.currentLoop > 0) {
            s += L" \u2022 Loop " + std::to_wstring(m_lastStats.currentLoop);
        }
        s += L" \u2022 Playing";
        m_statusText.Text(s);
    } else if (!m_lastStats.statusDetail.empty()) {
        m_statusText.Text(prefix + L" \u2022 " + m_lastStats.statusDetail);
    } else {
        m_statusText.Text(prefix + L" \u2022 Ready");
    }
}

void MacroView::UpdateRepeatModeEnabledState() {
    m_loopCountBox.IsEnabled(m_doc.playback.repeatMode == RepeatMode::Count);
    m_durationBox.IsEnabled(m_doc.playback.repeatMode == RepeatMode::Duration);
}

void MacroView::NotifyConfigChanged() {
    if (m_onConfigChanged) {
        m_onConfigChanged();
    }
}

} // namespace bp::ui
