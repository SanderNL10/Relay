#include "pch.h"
#include "ui/MacroView.h"
#include "core/JsonStorage.h"
#include "win32/PointPickerOverlay.h"

namespace bp::ui {

namespace mux = winrt::Microsoft::UI::Xaml;
namespace muxc = winrt::Microsoft::UI::Xaml::Controls;
namespace muxm = winrt::Microsoft::UI::Xaml::Media;

namespace {

muxm::SolidColorBrush SurfaceFill() {
    static thread_local muxm::SolidColorBrush b =
        muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(18, 255, 255, 255));
    return b;
}

muxm::SolidColorBrush SurfaceStroke() {
    static thread_local muxm::SolidColorBrush b =
        muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(22, 255, 255, 255));
    return b;
}

muxc::FontIcon MakeIcon(const wchar_t* glyph, double size = 16.0) {
    muxc::FontIcon ic;
    ic.FontFamily(muxm::FontFamily(L"Segoe Fluent Icons"));
    ic.Glyph(glyph);
    ic.FontSize(size);
    ic.Opacity(0.85);
    ic.VerticalAlignment(mux::VerticalAlignment::Center);
    return ic;
}

muxc::Border MakeSurfaceCard(mux::UIElement const& child) {
    muxc::Border card;
    card.Background(SurfaceFill());
    card.BorderBrush(SurfaceStroke());
    card.BorderThickness({ 1, 1, 1, 1 });
    card.CornerRadius({ 8, 8, 8, 8 });
    card.Padding({ 14, 10, 14, 10 });
    card.Child(child);
    return card;
}

muxc::Border MakeSettingsRow(
    const wchar_t* glyph,
    const wchar_t* title,
    const wchar_t* subtitle,
    mux::UIElement const& rightControl) {
    muxc::Border card;
    card.Background(SurfaceFill());
    card.BorderBrush(SurfaceStroke());
    card.BorderThickness({ 1, 1, 1, 1 });
    card.CornerRadius({ 8, 8, 8, 8 });
    card.Padding({ 16, 10, 16, 10 });

    muxc::Grid g;
    muxc::ColumnDefinition c0, c1, c2;
    c0.Width(mux::GridLengthHelper::Auto());
    c1.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    c2.Width(mux::GridLengthHelper::Auto());
    g.ColumnDefinitions().Append(c0);
    g.ColumnDefinitions().Append(c1);
    g.ColumnDefinitions().Append(c2);

    auto ic = MakeIcon(glyph, 16.0);
    ic.Margin({ 0, 0, 14, 0 });
    muxc::Grid::SetColumn(ic, 0);
    g.Children().Append(ic);

    muxc::StackPanel textCol;
    textCol.VerticalAlignment(mux::VerticalAlignment::Center);
    textCol.Spacing(1);

    muxc::TextBlock t;
    t.Text(title);
    t.FontSize(14);
    textCol.Children().Append(t);

    if (subtitle && subtitle[0] != L'\0') {
        muxc::TextBlock sub;
        sub.Text(subtitle);
        sub.FontSize(12);
        sub.Opacity(0.62);
        textCol.Children().Append(sub);
    }
    muxc::Grid::SetColumn(textCol, 1);
    g.Children().Append(textCol);

    if (rightControl) {
        if (auto fe = rightControl.try_as<mux::FrameworkElement>()) {
            fe.VerticalAlignment(mux::VerticalAlignment::Center);
            fe.Margin({ 12, 0, 0, 0 });
            muxc::Grid::SetColumn(fe, 2);
        }
        g.Children().Append(rightControl);
    }

    card.Child(g);
    return card;
}

muxc::NumberBox MakeCompactNum(const wchar_t* placeholder, double minV, double maxV, double step, double width) {
    muxc::NumberBox nb;
    if (placeholder) nb.PlaceholderText(placeholder);
    nb.Minimum(minV);
    nb.Maximum(maxV);
    nb.SmallChange(step);
    nb.Width(width);
    nb.NumberFormatter(MakeDotDecimalFormatter());
    nb.SpinButtonPlacementMode(muxc::NumberBoxSpinButtonPlacementMode::Hidden);
    return nb;
}

std::wstring FormatStepLine(size_t index, const MacroStep& s) {
    std::wstring prefix = L"#" + std::to_wstring(index + 1) + L"   ";
    switch (s.type) {
        case MacroStepType::Delay:
            return prefix + L"Wait " + std::to_wstring(s.delayMs) + L" ms";
        case MacroStepType::MouseClick:
            return prefix + ToString(s.button) + L" Click  (" + std::to_wstring(s.x) + L", " + std::to_wstring(s.y) + L")";
        case MacroStepType::MouseDown:
            return prefix + ToString(s.button) + L" Down  (" + std::to_wstring(s.x) + L", " + std::to_wstring(s.y) + L")";
        case MacroStepType::MouseUp:
            return prefix + ToString(s.button) + L" Up  (" + std::to_wstring(s.x) + L", " + std::to_wstring(s.y) + L")";
        case MacroStepType::MouseMove:
            return prefix + L"Move  (" + std::to_wstring(s.x) + L", " + std::to_wstring(s.y) + L")";
        case MacroStepType::MouseScroll:
            return prefix + L"Scroll " + (s.scrollDelta >= 0 ? L"+" : L"") + std::to_wstring(s.scrollDelta);
        case MacroStepType::KeyPress:
            return prefix + L"Key " + FormatHotkey(HotkeyBinding{ s.vkCode, s.modifiers, false });
        case MacroStepType::KeyDown:
            return prefix + L"Key Down " + FormatHotkey(HotkeyBinding{ s.vkCode, s.modifiers, false });
        case MacroStepType::KeyUp:
            return prefix + L"Key Up " + FormatHotkey(HotkeyBinding{ s.vkCode, s.modifiers, false });
        case MacroStepType::TextType:
            return prefix + L"Type \"" + s.text + L"\"";
    }
    return prefix + L"Step";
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
    , m_onPlayToggle(std::move(onPlayToggle)) {
    BuildUi();
    SyncFromDocument();
}

MacroView::~MacroView() {
    *m_alive = false;
}

mux::UIElement MacroView::Root() const {
    return m_root;
}

void MacroView::BuildUi() {
    m_root = muxc::Grid();
    muxc::RowDefinition bodyRow, footerRow;
    bodyRow.Height(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
    footerRow.Height(mux::GridLengthHelper::Auto());
    m_root.RowDefinitions().Append(bodyRow);
    m_root.RowDefinitions().Append(footerRow);

    muxc::ScrollViewer scroll;
    scroll.Padding({ 20, 6, 20, 12 });
    muxc::Grid::SetRow(scroll, 0);

    muxc::StackPanel contentStack;
    contentStack.Spacing(14);

    // 1. Step timeline + always-visible manual builder + context-aware inline editor
    {
        muxc::StackPanel body;
        body.Spacing(8);

        muxc::Border listBox;
        listBox.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(14, 255, 255, 255)));
        listBox.BorderBrush(SurfaceStroke());
        listBox.BorderThickness({ 1, 1, 1, 1 });
        listBox.CornerRadius({ 6, 6, 6, 6 });

        muxc::Grid listOverlay;
        m_stepList = muxc::ListView();
        m_stepList.Height(150);
        m_stepList.SelectionMode(muxc::ListViewSelectionMode::Single);
        m_stepList.SelectionChanged([this](auto&&, auto&&) {
            if (!m_syncing) LoadSelectedStepIntoEditor();
        });

        m_emptyHint = muxc::TextBlock();
        m_emptyHint.Text(L"No steps yet. Press " + m_recKeyLabel + L" to record, or use + Capture Keys / + Pick Position below.");
        m_emptyHint.FontSize(12);
        m_emptyHint.Opacity(0.55);
        m_emptyHint.HorizontalAlignment(mux::HorizontalAlignment::Center);
        m_emptyHint.VerticalAlignment(mux::VerticalAlignment::Center);
        m_emptyHint.IsHitTestVisible(false);

        listOverlay.Children().Append(m_stepList);
        listOverlay.Children().Append(m_emptyHint);
        listBox.Child(listOverlay);
        body.Children().Append(listBox);

        // Always-visible manual step builder (no recording required)
        muxc::StackPanel tools;
        tools.Orientation(muxc::Orientation::Horizontal);
        tools.Spacing(6);

        auto mkBtn = [](const wchar_t* text) {
            muxc::Button b;
            b.Content(winrt::box_value(text));
            b.FontSize(12);
            b.Padding({ 9, 5, 9, 5 });
            b.CornerRadius({ 6, 6, 6, 6 });
            return b;
        };

        auto isModifierVk = [](uint32_t vk) {
            return vk == VK_SHIFT || vk == VK_LSHIFT || vk == VK_RSHIFT ||
                   vk == VK_CONTROL || vk == VK_LCONTROL || vk == VK_RCONTROL ||
                   vk == VK_MENU || vk == VK_LMENU || vk == VK_RMENU ||
                   vk == VK_LWIN || vk == VK_RWIN;
        };
        auto readModifiers = []() -> uint32_t {
            uint32_t m = 0;
            if ((GetKeyState(VK_CONTROL) & 0x8000) != 0) m |= 1u;
            if ((GetKeyState(VK_MENU) & 0x8000) != 0) m |= 2u;
            if ((GetKeyState(VK_SHIFT) & 0x8000) != 0) m |= 4u;
            if (((GetKeyState(VK_LWIN) & 0x8000) != 0) || ((GetKeyState(VK_RWIN) & 0x8000) != 0)) m |= 8u;
            return m;
        };

        auto stopSeqCapture = [this]() {
            m_capturingKeySequence = false;
            const auto& p = GetThemePalette(m_accentPreset);
            if (m_captureSeqBtn) {
                m_captureSeqBtn.Content(winrt::box_value(L"+ Capture Keys"));
                m_captureSeqBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(44, p.light.r, p.light.g, p.light.b)));
            }
            if (m_captureSeqHint) {
                m_captureSeqHint.Visibility(mux::Visibility::Collapsed);
            }
        };

        m_captureSeqBtn = mkBtn(L"+ Capture Keys");
        m_captureSeqBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(42, 76, 194, 255)));
        m_captureSeqBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(80, 76, 194, 255)));
        m_captureSeqBtn.Click([this, stopSeqCapture](auto&&, auto&&) {
            if (m_state == EngineState::Recording || m_state == EngineState::PlayingMacro) return;
            if (m_capturingKeySequence) {
                stopSeqCapture();
                return;
            }
            const auto& p = GetThemePalette(m_accentPreset);
            m_capturingKeySequence = true;
            m_captureSeqBtn.Content(winrt::box_value(L"Done Capturing (Esc)"));
            m_captureSeqBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(160, p.accent.r, p.accent.g, p.accent.b)));
            if (m_captureSeqHint) {
                m_captureSeqHint.Visibility(mux::Visibility::Visible);
            }
            m_captureSeqBtn.Focus(mux::FocusState::Programmatic);
        });
        m_captureSeqBtn.PreviewKeyDown([this, isModifierVk, readModifiers, stopSeqCapture](auto&&, mux::Input::KeyRoutedEventArgs const& args) {
            if (!m_capturingKeySequence) return;
            args.Handled(true);
            uint32_t vk = static_cast<uint32_t>(args.Key());
            if (vk == VK_ESCAPE) {
                stopSeqCapture();
                return;
            }
            if (isModifierVk(vk)) return;
            MacroStep s;
            s.type = MacroStepType::KeyPress;
            s.vkCode = vk;
            s.modifiers = readModifiers();
            s.usePosition = false;
            InsertStepAfterSelection(std::move(s));
            m_captureSeqBtn.Focus(mux::FocusState::Programmatic);
        });
        m_captureSeqBtn.LostFocus([this, stopSeqCapture](auto&&, auto&&) {
            if (m_capturingKeySequence) {
                stopSeqCapture();
            }
        });

        m_pickPosBtn = mkBtn(L"+ Pick Position");
        m_pickPosBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(32, 76, 194, 255)));
        m_pickPosBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(65, 76, 194, 255)));
        m_pickPosBtn.Click([this, stopSeqCapture](auto&&, auto&&) {
            if (m_state == EngineState::Recording || m_state == EngineState::PlayingMacro) return;
            stopSeqCapture();
            auto alive = m_alive;
            PointPickerOverlay::PickPointAsync([this, alive](std::optional<std::pair<int32_t, int32_t>> pt) {
                if (!pt) return;
                m_dispatcher.TryEnqueue([this, alive, pt]() {
                    if (!*alive) return;
                    MacroStep s;
                    s.type = MacroStepType::MouseClick;
                    s.button = MouseButton::Left;
                    s.x = pt->first;
                    s.y = pt->second;
                    s.usePosition = true;
                    InsertStepAfterSelection(std::move(s));
                });
            });
        });

        auto addWait = mkBtn(L"+ Wait");
        addWait.Click([this, stopSeqCapture](auto&&, auto&&) {
            stopSeqCapture();
            MacroStep s; s.type = MacroStepType::Delay; s.delayMs = 100; s.usePosition = false;
            InsertStepAfterSelection(std::move(s));
        });
        auto addText = mkBtn(L"+ Text");
        addText.Click([this, stopSeqCapture](auto&&, auto&&) {
            stopSeqCapture();
            MacroStep s; s.type = MacroStepType::TextType; s.text = L"Hello"; s.usePosition = false;
            InsertStepAfterSelection(std::move(s));
        });
        m_copyBtn = mkBtn(L"Copy");
        m_copyBtn.Click([this](auto&&, auto&&) {
            int32_t sel = m_stepList.SelectedIndex();
            if (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
                InsertStepAfterSelection(m_doc.steps[static_cast<size_t>(sel)]);
            }
        });
        m_upBtn = mkBtn(L"Up");
        m_upBtn.Click([this](auto&&, auto&&) {
            int32_t sel = m_stepList.SelectedIndex();
            if (sel > 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
                std::swap(m_doc.steps[static_cast<size_t>(sel)], m_doc.steps[static_cast<size_t>(sel - 1)]);
                RefreshStepList(sel - 1);
                NotifyConfigChanged();
            }
        });
        m_downBtn = mkBtn(L"Down");
        m_downBtn.Click([this](auto&&, auto&&) {
            int32_t sel = m_stepList.SelectedIndex();
            if (sel >= 0 && static_cast<size_t>(sel + 1) < m_doc.steps.size()) {
                std::swap(m_doc.steps[static_cast<size_t>(sel)], m_doc.steps[static_cast<size_t>(sel + 1)]);
                RefreshStepList(sel + 1);
                NotifyConfigChanged();
            }
        });
        m_delBtn = mkBtn(L"Delete");
        m_delBtn.Click([this](auto&&, auto&&) {
            int32_t sel = m_stepList.SelectedIndex();
            if (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size()) {
                m_doc.steps.erase(m_doc.steps.begin() + sel);
                int32_t next = m_doc.steps.empty() ? -1 : std::min<int32_t>(sel, static_cast<int32_t>(m_doc.steps.size()) - 1);
                RefreshStepList(next);
                NotifyConfigChanged();
            }
        });

        for (auto& b : { m_captureSeqBtn, m_pickPosBtn, addWait, addText, m_copyBtn, m_upBtn, m_downBtn, m_delBtn }) {
            tools.Children().Append(b);
        }
        body.Children().Append(tools);

        m_captureSeqHint = muxc::TextBlock();
        m_captureSeqHint.Text(L"Listening: press keys in sequence (Ctrl/Alt/Shift combos supported). Press Esc when done.");
        m_captureSeqHint.FontSize(11.5);
        m_captureSeqHint.Foreground(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 116, 209, 255)));
        m_captureSeqHint.Visibility(mux::Visibility::Collapsed);
        body.Children().Append(m_captureSeqHint);

        // Collapsible recording capture filters (only needed when live-recording)
        muxc::Expander editExp;
        editExp.Header(winrt::box_value(L"Recording capture filters"));
        editExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        editExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
        editExp.CornerRadius({ 8, 8, 8, 8 });
        editExp.IsExpanded(false);

        muxc::StackPanel filterRow;
        filterRow.Orientation(muxc::Orientation::Horizontal);
        filterRow.Spacing(8);

        muxc::TextBlock fl;
        fl.Text(L"Capture:");
        fl.FontSize(12);
        fl.Opacity(0.65);
        fl.VerticalAlignment(mux::VerticalAlignment::Center);
        filterRow.Children().Append(fl);

        auto addFilter = [this](const wchar_t* lbl, bool& field, muxc::CheckBox& outCb) {
            outCb = muxc::CheckBox();
            outCb.Content(winrt::box_value(lbl));
            outCb.MinWidth(0);
            outCb.Padding({ 4, 0, 4, 0 });
            outCb.IsChecked(field);
            auto handler = [this, &field, &outCb](auto&&, auto&&) {
                if (m_syncing) return;
                field = outCb.IsChecked() && outCb.IsChecked().Value();
                NotifyConfigChanged();
            };
            outCb.Checked(handler);
            outCb.Unchecked(handler);
            return outCb;
        };

        filterRow.Children().Append(addFilter(L"Clicks", m_filters.recordClicks, m_filterClicks));
        filterRow.Children().Append(addFilter(L"Scroll", m_filters.recordScroll, m_filterScroll));
        filterRow.Children().Append(addFilter(L"Keys", m_filters.recordKeys, m_filterKeys));
        filterRow.Children().Append(addFilter(L"Moves", m_filters.recordMoves, m_filterMoves));
        filterRow.Children().Append(addFilter(L"Delays", m_filters.recordDelays, m_filterDelays));
        editExp.Content(filterRow);
        body.Children().Append(editExp);

        // Context-aware inline editor (collapsed until a step is clicked)
        muxc::StackPanel editRow;
        editRow.Orientation(muxc::Orientation::Horizontal);
        editRow.Spacing(6);

        m_editDelayBox = MakeCompactNum(L"ms", 0, 600000, 10, 76);
        m_editBtnCombo = muxc::ComboBox();
        m_editBtnCombo.Width(110);
        for (auto s : { L"Left", L"Right", L"Middle", L"Side Back", L"Side Forward" }) m_editBtnCombo.Items().Append(winrt::box_value(s));

        m_editXBox = MakeCompactNum(L"X", -32768, 32767, 1, 68);
        m_editYBox = MakeCompactNum(L"Y", -32768, 32767, 1, 68);
        m_editPickBtn = mkBtn(L"Pick");
        m_editPickBtn.Click([this](auto&&, auto&&) {
            auto alive = m_alive;
            PointPickerOverlay::PickPointAsync([this, alive](std::optional<std::pair<int32_t, int32_t>> pt) {
                if (!pt) return;
                m_dispatcher.TryEnqueue([this, alive, pt]() {
                    if (!*alive) return;
                    m_editXBox.Value(pt->first);
                    m_editYBox.Value(pt->second);
                    ApplyEditorToSelectedStep();
                });
            });
        });

        m_editKeyBtn = mkBtn(L"Key: A");
        m_editKeyBtn.Click([this](auto&&, auto&&) {
            m_capturingStepKey = true;
            m_editKeyBtn.Content(winrt::box_value(L"Press key..."));
        });
        m_editKeyBtn.PreviewKeyDown([this, isModifierVk, readModifiers](auto&&, mux::Input::KeyRoutedEventArgs const& args) {
            if (!m_capturingStepKey) return;
            args.Handled(true);
            uint32_t vk = static_cast<uint32_t>(args.Key());
            if (vk == VK_ESCAPE) {
                m_capturingStepKey = false;
                m_editKeyBtn.Content(winrt::box_value(L"Key: " + FormatHotkey(HotkeyBinding{ m_editVkCode, m_editModifiers, false })));
                return;
            }
            if (isModifierVk(vk)) return;
            m_capturingStepKey = false;
            m_editVkCode = vk;
            m_editModifiers = readModifiers();
            m_editKeyBtn.Content(winrt::box_value(L"Key: " + FormatHotkey(HotkeyBinding{ m_editVkCode, m_editModifiers, false })));
            ApplyEditorToSelectedStep();
        });

        m_editTextBox = muxc::TextBox();
        m_editTextBox.PlaceholderText(L"Text to type...");
        m_editTextBox.Width(200);

        auto applyBtn = mkBtn(L"Apply");
        applyBtn.Click([this](auto&&, auto&&) { ApplyEditorToSelectedStep(); });

        editRow.Children().Append(m_editDelayBox);
        editRow.Children().Append(m_editBtnCombo);
        editRow.Children().Append(m_editXBox);
        editRow.Children().Append(m_editYBox);
        editRow.Children().Append(m_editPickBtn);
        editRow.Children().Append(m_editKeyBtn);
        editRow.Children().Append(m_editTextBox);
        editRow.Children().Append(applyBtn);

        m_editorCard = MakeSurfaceCard(editRow);
        m_editorCard.Visibility(mux::Visibility::Collapsed);
        body.Children().Append(m_editorCard);

        contentStack.Children().Append(MakeSurfaceCard(body));
    }

    // 2. Fluent 2 Playback Options stack (6px rhythm, matching Auto Clicker)
    {
        muxc::StackPanel opts;
        opts.Spacing(6);

        // Playback speed
        muxc::StackPanel speedRight;
        speedRight.Orientation(muxc::Orientation::Horizontal);
        speedRight.Spacing(5);
        for (double mult : { 0.5, 1.0, 2.0, 4.0 }) {
            muxc::Button b;
            wchar_t lbl[16]{};
            swprintf_s(lbl, mult == 0.5 ? L"0.5x" : L"%.0fx", mult);
            b.Content(winrt::box_value(lbl));
            b.FontSize(11);
            b.Padding({ 8, 4, 8, 4 });
            b.CornerRadius({ 6, 6, 6, 6 });
            b.Click([this, mult](auto&&, auto&&) {
                m_doc.playback.speedMultiplier = mult;
                m_syncing = true;
                m_speedBox.Value(mult);
                m_syncing = false;
                NotifyConfigChanged();
            });
            speedRight.Children().Append(b);
        }
        m_speedBox = MakeCompactNum(L"1.0", 0.1, 20.0, 0.25, 62);
        m_speedBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue()) || args.NewValue() <= 0.0) return;
            m_doc.playback.speedMultiplier = std::clamp(args.NewValue(), 0.1, 20.0);
            NotifyConfigChanged();
        });
        speedRight.Children().Append(m_speedBox);
        opts.Children().Append(MakeSettingsRow(L"\uEC4A", L"Playback speed", L"Scale recorded delays", speedRight));

        // Repeat
        muxc::StackPanel repRight;
        repRight.Orientation(muxc::Orientation::Horizontal);
        repRight.Spacing(6);
        m_repeatCombo = muxc::ComboBox();
        m_repeatCombo.Width(130);
        m_repeatCombo.Items().Append(winrt::box_value(L"Until stopped"));
        m_repeatCombo.Items().Append(winrt::box_value(L"Loop times"));
        m_repeatCombo.Items().Append(winrt::box_value(L"Timed (sec)"));
        m_repeatCombo.SelectionChanged([this](auto&&, auto&&) {
            if (m_syncing || m_repeatCombo.SelectedIndex() < 0) return;
            m_doc.playback.repeatMode = static_cast<RepeatMode>(m_repeatCombo.SelectedIndex());
            UpdateVisibility();
            NotifyConfigChanged();
        });
        m_loopCountBox = MakeCompactNum(L"1", 1, 100000, 1, 66);
        m_loopCountBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_doc.playback.loopCount = std::max(1, static_cast<int32_t>(std::llround(args.NewValue())));
            NotifyConfigChanged();
        });
        m_durationBox = MakeCompactNum(L"30", 1, 86400, 5, 66);
        m_durationBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_doc.playback.repeatDurationSec = std::max(1.0, args.NewValue());
            NotifyConfigChanged();
        });
        repRight.Children().Append(m_repeatCombo);
        repRight.Children().Append(m_loopCountBox);
        repRight.Children().Append(m_durationBox);
        opts.Children().Append(MakeSettingsRow(L"\uE8EE", L"Repeat", L"How many times to replay", repRight));

        // Human-like timing
        m_humanizeToggle = muxc::ToggleSwitch();
        m_humanizeToggle.OnContent(winrt::box_value(L"On"));
        m_humanizeToggle.OffContent(winrt::box_value(L"Off"));
        m_humanizeToggle.MinWidth(0);
        m_humanizeToggle.Toggled([this](auto&&, auto&&) {
            if (m_syncing) return;
            bool on = m_humanizeToggle.IsOn();
            m_doc.playback.pacing.enabled = on;
            m_doc.playback.pacing.driftEnabled = on;
            NotifyConfigChanged();
        });
        opts.Children().Append(MakeSettingsRow(L"\uE77B", L"Human-like timing", L"Slightly varies delays and click positions", m_humanizeToggle));

        // Saved macro library
        muxc::StackPanel libBody;
        libBody.Spacing(6);
        muxc::StackPanel libRow;
        libRow.Orientation(muxc::Orientation::Horizontal);
        libRow.Spacing(6);

        m_nameBox = muxc::TextBox();
        m_nameBox.PlaceholderText(L"Macro name...");
        m_nameBox.Width(210);

        muxc::Button saveBtn;
        saveBtn.Content(winrt::box_value(L"Save"));
        saveBtn.Click([this](auto&&, auto&&) {
            std::wstring name = m_nameBox.Text().c_str();
            if (name.empty()) return;
            m_doc.name = name;
            bool ok = JsonStorage::SaveMacro(m_doc);
            RefreshMacroLibrary();
            m_libraryStatus.Text(ok ? (L"Saved \"" + name + L"\".") : L"Save failed.");
            NotifyConfigChanged();
        });

        m_savedCombo = muxc::ComboBox();
        m_savedCombo.PlaceholderText(L"Saved macros");
        m_savedCombo.Width(230);

        muxc::Button loadBtn;
        loadBtn.Content(winrt::box_value(L"Load"));
        loadBtn.Click([this](auto&&, auto&&) {
            auto sel = m_savedCombo.SelectedItem().try_as<winrt::hstring>();
            if (!sel) return;
            MacroDocument loaded;
            if (JsonStorage::LoadMacro(sel->c_str(), loaded)) {
                m_doc = std::move(loaded);
                SyncFromDocument();
                m_libraryStatus.Text(L"Loaded \"" + m_doc.name + L"\".");
                NotifyConfigChanged();
            }
        });

        muxc::Button delBtn;
        delBtn.Content(winrt::box_value(L"Delete"));
        delBtn.Click([this](auto&&, auto&&) {
            auto sel = m_savedCombo.SelectedItem().try_as<winrt::hstring>();
            if (!sel) return;
            JsonStorage::DeleteMacro(sel->c_str());
            RefreshMacroLibrary();
            m_libraryStatus.Text(L"Deleted.");
        });

        libRow.Children().Append(m_nameBox);
        libRow.Children().Append(saveBtn);
        libRow.Children().Append(m_savedCombo);
        libRow.Children().Append(loadBtn);
        libRow.Children().Append(delBtn);

        m_libraryStatus = muxc::TextBlock();
        m_libraryStatus.FontSize(11);
        m_libraryStatus.Opacity(0.65);

        libBody.Children().Append(libRow);
        libBody.Children().Append(m_libraryStatus);
        opts.Children().Append(MakeSurfaceCard(libBody));

        contentStack.Children().Append(opts);
    }

    scroll.Content(contentStack);
    m_root.Children().Append(scroll);

    // Pinned bottom Record / Play / Clear bar (always visible, matching Auto Clicker footer)
    {
        m_footerCard = muxc::Border();
        m_footerCard.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(145, 9, 25, 51)));
        m_footerCard.BorderBrush(SurfaceStroke());
        m_footerCard.BorderThickness({ 0, 1, 0, 0 });
        m_footerCard.Padding({ 20, 10, 20, 14 });
        muxc::Grid::SetRow(m_footerCard, 1);

        muxc::StackPanel footerStack;
        footerStack.Spacing(8);

        m_statusText = muxc::TextBlock();
        m_statusText.Text(L"0 steps");
        m_statusText.FontSize(12);
        m_statusText.Opacity(0.75);
        m_statusText.HorizontalAlignment(mux::HorizontalAlignment::Center);
        footerStack.Children().Append(m_statusText);

        muxc::Grid bar;
        bar.ColumnSpacing(8);
        muxc::ColumnDefinition c0, c1, c2;
        c0.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
        c1.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
        c2.Width(mux::GridLengthHelper::Auto());
        bar.ColumnDefinitions().Append(c0);
        bar.ColumnDefinitions().Append(c1);
        bar.ColumnDefinitions().Append(c2);

        m_recordBtn = muxc::Button();
        m_recordBtn.Content(winrt::box_value(L"Record (" + m_recKeyLabel + L")"));
        m_recordBtn.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        m_recordBtn.Padding({ 0, 10, 0, 10 });
        m_recordBtn.FontSize(13.5);
        m_recordBtn.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
        m_recordBtn.CornerRadius({ 8, 8, 8, 8 });
        m_recordBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(190, 210, 45, 45)));
        m_recordBtn.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
        m_recordBtn.Click([this](auto&&, auto&&) { if (m_onRecordToggle) m_onRecordToggle(); });
        muxc::Grid::SetColumn(m_recordBtn, 0);

        m_playBtn = muxc::Button();
        m_playBtn.Content(winrt::box_value(L"Play (" + m_playKeyLabel + L")"));
        m_playBtn.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        m_playBtn.Padding({ 0, 10, 0, 10 });
        m_playBtn.FontSize(13.5);
        m_playBtn.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
        m_playBtn.CornerRadius({ 8, 8, 8, 8 });
        m_playBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 26, 133, 214)));
        m_playBtn.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
        m_playBtn.Click([this](auto&&, auto&&) { if (m_onPlayToggle) m_onPlayToggle(); });
        muxc::Grid::SetColumn(m_playBtn, 1);

        m_clearBtn = muxc::Button();
        m_clearBtn.Content(winrt::box_value(L"Clear"));
        m_clearBtn.Padding({ 16, 10, 16, 10 });
        m_clearBtn.FontSize(13.5);
        m_clearBtn.CornerRadius({ 8, 8, 8, 8 });
        m_clearBtn.Click([this](auto&&, auto&&) {
            if (m_state == EngineState::Recording || m_state == EngineState::PlayingMacro) return;
            m_doc.steps.clear();
            RefreshStepList();
            NotifyConfigChanged();
        });
        muxc::Grid::SetColumn(m_clearBtn, 2);

        bar.Children().Append(m_recordBtn);
        bar.Children().Append(m_playBtn);
        bar.Children().Append(m_clearBtn);
        footerStack.Children().Append(bar);

        m_footerCard.Child(footerStack);
        m_root.Children().Append(m_footerCard);
    }
}

void MacroView::SyncFromDocument() {
    m_syncing = true;
    m_filterClicks.IsChecked(m_filters.recordClicks);
    m_filterScroll.IsChecked(m_filters.recordScroll);
    m_filterKeys.IsChecked(m_filters.recordKeys);
    m_filterMoves.IsChecked(m_filters.recordMoves);
    m_filterDelays.IsChecked(m_filters.recordDelays);
    m_speedBox.Value(std::clamp(m_doc.playback.speedMultiplier, 0.1, 20.0));
    m_repeatCombo.SelectedIndex(std::clamp(static_cast<int>(m_doc.playback.repeatMode), 0, 2));
    m_loopCountBox.Value(std::max(1, m_doc.playback.loopCount));
    m_durationBox.Value(std::max(1.0, m_doc.playback.repeatDurationSec));
    m_humanizeToggle.IsOn(m_doc.playback.pacing.enabled);
    m_nameBox.Text(m_doc.name);
    RefreshStepList();
    RefreshMacroLibrary();
    UpdateVisibility();
    m_syncing = false;
}

void MacroView::AppendRecordedStep(const MacroStep& step) {
    if (!m_stepList) return;
    // MainWindow appends to m_doc.steps before calling AppendRecordedStep
    const size_t idx = m_doc.steps.empty() ? 0 : m_doc.steps.size() - 1;
    m_stepList.Items().Append(winrt::box_value(FormatStepLine(idx, step)));
    if (m_stepList.Items().Size() > 0) {
        m_stepList.ScrollIntoView(m_stepList.Items().GetAt(m_stepList.Items().Size() - 1));
    }
    UpdateStatusSummary();
}

void MacroView::SetHotkeyTexts(const std::wstring& recKey, const std::wstring& playKey) {
    m_recKeyLabel = recKey.empty() ? L"Unbound" : recKey;
    m_playKeyLabel = playKey.empty() ? L"Unbound" : playKey;
    if (m_recordBtn) {
        m_recordBtn.Content(winrt::box_value((m_state == EngineState::Recording ? L"Stop (" : L"Record (") + m_recKeyLabel + L")"));
    }
    if (m_playBtn) {
        m_playBtn.Content(winrt::box_value((m_state == EngineState::PlayingMacro ? L"Stop (" : L"Play (") + m_playKeyLabel + L")"));
    }
    if (m_emptyHint) {
        m_emptyHint.Text(L"No steps yet. Press " + m_recKeyLabel + L" to record, or use + Capture Keys / + Pick Position below.");
    }
    UpdateStatusSummary();
}

void MacroView::ApplyAccentPreset(int32_t presetIdx) {
    m_accentPreset = presetIdx;
    const auto& p = GetThemePalette(presetIdx);
    if (m_playBtn) {
        m_playBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, p.accent.r, p.accent.g, p.accent.b)));
    }
    if (m_captureSeqBtn && !m_capturingKeySequence) {
        m_captureSeqBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(44, p.light.r, p.light.g, p.light.b)));
        m_captureSeqBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(88, p.light.r, p.light.g, p.light.b)));
    }
    if (m_pickPosBtn) {
        m_pickPosBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(32, p.light.r, p.light.g, p.light.b)));
        m_pickPosBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(68, p.light.r, p.light.g, p.light.b)));
    }
    if (m_captureSeqHint) {
        m_captureSeqHint.Foreground(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, p.light.r, p.light.g, p.light.b)));
    }
    if (m_footerCard) {
        m_footerCard.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(150, p.fallback.r, p.fallback.g, p.fallback.b)));
    }
}

void MacroView::UpdateLiveStats(const LiveStats& stats) {
    m_state = stats.state;
    if (m_recordBtn) {
        m_recordBtn.Content(winrt::box_value((m_state == EngineState::Recording ? L"Stop (" : L"Record (") + m_recKeyLabel + L")"));
    }
    if (m_playBtn) {
        m_playBtn.Content(winrt::box_value((m_state == EngineState::PlayingMacro ? L"Stop (" : L"Play (") + m_playKeyLabel + L")"));
    }
    if (m_statusText) {
        if (m_state == EngineState::Recording) {
            m_statusText.Text(L"Rec: " + std::to_wstring(m_doc.steps.size()));
        } else if (m_state == EngineState::PlayingMacro) {
            m_statusText.Text(std::to_wstring(stats.currentMacroStep + 1) + L"/" + std::to_wstring(stats.totalMacroSteps));
        } else {
            UpdateStatusSummary();
        }
    }
}

void MacroView::RefreshStepList(int32_t selectIndex) {
    m_syncing = true;
    m_stepList.Items().Clear();
    for (size_t i = 0; i < m_doc.steps.size(); ++i) {
        m_stepList.Items().Append(winrt::box_value(FormatStepLine(i, m_doc.steps[i])));
    }
    if (selectIndex >= 0 && static_cast<size_t>(selectIndex) < m_doc.steps.size()) {
        m_stepList.SelectedIndex(selectIndex);
    } else {
        m_editorCard.Visibility(mux::Visibility::Collapsed);
    }
    UpdateStatusSummary();
    m_syncing = false;
    LoadSelectedStepIntoEditor();
}

void MacroView::LoadSelectedStepIntoEditor() {
    int32_t sel = m_stepList.SelectedIndex();
    const bool hasSel = (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size());
    if (m_copyBtn) m_copyBtn.IsEnabled(hasSel);
    if (m_upBtn) m_upBtn.IsEnabled(hasSel && sel > 0);
    if (m_downBtn) m_downBtn.IsEnabled(hasSel && static_cast<size_t>(sel + 1) < m_doc.steps.size());
    if (m_delBtn) m_delBtn.IsEnabled(hasSel);

    if (!hasSel) {
        m_capturingStepKey = false;
        m_editorCard.Visibility(mux::Visibility::Collapsed);
        return;
    }

    const MacroStep& s = m_doc.steps[static_cast<size_t>(sel)];
    m_editorCard.Visibility(mux::Visibility::Visible);

    const bool isDelay = (s.type == MacroStepType::Delay);
    const bool isMousePos = (s.type == MacroStepType::MouseClick || s.type == MacroStepType::MouseDown ||
                             s.type == MacroStepType::MouseUp || s.type == MacroStepType::MouseMove);
    const bool isMouseBtn = (s.type == MacroStepType::MouseClick || s.type == MacroStepType::MouseDown || s.type == MacroStepType::MouseUp);
    const bool isKey = (s.type == MacroStepType::KeyPress || s.type == MacroStepType::KeyDown || s.type == MacroStepType::KeyUp);
    const bool isText = (s.type == MacroStepType::TextType);

    m_editDelayBox.Visibility(isDelay ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_editBtnCombo.Visibility(isMouseBtn ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_editXBox.Visibility(isMousePos ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_editYBox.Visibility(isMousePos ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_editPickBtn.Visibility(isMousePos ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_editKeyBtn.Visibility(isKey ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_editTextBox.Visibility(isText ? mux::Visibility::Visible : mux::Visibility::Collapsed);

    m_editDelayBox.Value(s.delayMs);
    m_editBtnCombo.SelectedIndex(std::clamp(static_cast<int>(s.button), 0, 4));
    m_editXBox.Value(s.x);
    m_editYBox.Value(s.y);
    m_capturingStepKey = false;
    m_editVkCode = s.vkCode;
    m_editModifiers = s.modifiers;
    m_editKeyBtn.Content(winrt::box_value(L"Key: " + FormatHotkey(HotkeyBinding{ m_editVkCode, m_editModifiers, false })));
    m_editTextBox.Text(s.text);
}

void MacroView::ApplyEditorToSelectedStep() {
    int32_t sel = m_stepList.SelectedIndex();
    if (sel < 0 || static_cast<size_t>(sel) >= m_doc.steps.size()) return;

    MacroStep& s = m_doc.steps[static_cast<size_t>(sel)];
    if (!std::isnan(m_editDelayBox.Value())) s.delayMs = std::max(0, static_cast<int32_t>(std::llround(m_editDelayBox.Value())));
    if (m_editBtnCombo.SelectedIndex() >= 0) s.button = static_cast<MouseButton>(m_editBtnCombo.SelectedIndex());
    if (!std::isnan(m_editXBox.Value())) s.x = static_cast<int32_t>(std::llround(m_editXBox.Value()));
    if (!std::isnan(m_editYBox.Value())) s.y = static_cast<int32_t>(std::llround(m_editYBox.Value()));
    s.vkCode = m_editVkCode;
    s.modifiers = m_editModifiers;
    s.text = m_editTextBox.Text().c_str();

    RefreshStepList(sel);
    NotifyConfigChanged();
}

void MacroView::InsertStepAfterSelection(MacroStep step) {
    if (m_state == EngineState::Recording || m_state == EngineState::PlayingMacro) return;
    int32_t sel = m_stepList.SelectedIndex();
    int32_t insertAt = (sel >= 0 && static_cast<size_t>(sel) < m_doc.steps.size())
        ? sel + 1
        : static_cast<int32_t>(m_doc.steps.size());
    m_doc.steps.insert(m_doc.steps.begin() + insertAt, std::move(step));
    RefreshStepList(insertAt);
    NotifyConfigChanged();
}

void MacroView::RefreshMacroLibrary() {
    if (!m_savedCombo) return;
    m_savedCombo.Items().Clear();
    for (const auto& name : JsonStorage::ListMacros()) {
        m_savedCombo.Items().Append(winrt::box_value(name));
    }
}

void MacroView::UpdateVisibility() {
    m_loopCountBox.Visibility(m_doc.playback.repeatMode == RepeatMode::Count ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_durationBox.Visibility(m_doc.playback.repeatMode == RepeatMode::Duration ? mux::Visibility::Visible : mux::Visibility::Collapsed);
}

void MacroView::UpdateStatusSummary() {
    const bool empty = m_doc.steps.empty();
    const bool busy = (m_state == EngineState::Recording || m_state == EngineState::PlayingMacro);
    if (m_emptyHint) m_emptyHint.Visibility(empty ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    if (m_playBtn) m_playBtn.IsEnabled(!empty || m_state == EngineState::PlayingMacro);
    if (m_clearBtn) m_clearBtn.IsEnabled(!empty && !busy);
    if (!m_statusText) return;

    int64_t totalMs = 0;
    for (const auto& s : m_doc.steps) {
        if (s.type == MacroStepType::Delay) totalMs += std::max(0, s.delayMs);
    }
    std::wstring rep;
    if (m_doc.playback.repeatMode == RepeatMode::UntilStopped) rep = L"Until stopped";
    else if (m_doc.playback.repeatMode == RepeatMode::Count) rep = L"Loop " + std::to_wstring(m_doc.playback.loopCount) + L"x";
    else rep = std::to_wstring(static_cast<int>(std::llround(m_doc.playback.repeatDurationSec))) + L"s";

    wchar_t buf[128]{};
    if (empty) {
        swprintf_s(buf, L"0 steps  \u00B7  Press %s to record", m_recKeyLabel.c_str());
    } else if (totalMs >= 1000) {
        swprintf_s(buf, L"%s: %zu steps (%.1fs)  \u00B7  %.1fx  \u00B7  %s",
            m_playKeyLabel.c_str(), m_doc.steps.size(), static_cast<double>(totalMs) / 1000.0,
            m_doc.playback.speedMultiplier, rep.c_str());
    } else {
        swprintf_s(buf, L"%s: %zu steps  \u00B7  %.1fx  \u00B7  %s",
            m_playKeyLabel.c_str(), m_doc.steps.size(), m_doc.playback.speedMultiplier, rep.c_str());
    }
    m_statusText.Text(buf);
}

void MacroView::NotifyConfigChanged() {
    UpdateStatusSummary();
    if (m_onConfigChanged) m_onConfigChanged();
}

} // namespace bp::ui
