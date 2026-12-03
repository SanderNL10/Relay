#include "pch.h"
#include "ui/AutoClickerView.h"
#include "core/HighResTimer.h"
#include "win32/PointPickerOverlay.h"

namespace bp::ui {

namespace mux = winrt::Microsoft::UI::Xaml;
namespace muxc = winrt::Microsoft::UI::Xaml::Controls;
namespace muxm = winrt::Microsoft::UI::Xaml::Media;

namespace {

constexpr double kMinIntervalMs = 0.0;
constexpr double kMaxIntervalMs = 3600000000.0;

muxc::FontIcon MakeIcon(const wchar_t* glyph, double size = 16.0) {
    muxc::FontIcon ic;
    ic.FontFamily(muxm::FontFamily(L"Segoe Fluent Icons"));
    ic.Glyph(glyph);
    ic.FontSize(size);
    ic.Opacity(0.85);
    ic.VerticalAlignment(mux::VerticalAlignment::Center);
    return ic;
}

muxm::SolidColorBrush SurfaceFillBrush() {
    static thread_local muxm::SolidColorBrush brush =
        muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(18, 255, 255, 255));
    return brush;
}

muxm::SolidColorBrush SurfaceStrokeBrush() {
    static thread_local muxm::SolidColorBrush brush =
        muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(22, 255, 255, 255));
    return brush;
}

muxc::Border MakeSettingsRow(
    const wchar_t* glyph,
    const wchar_t* title,
    const wchar_t* subtitle,
    mux::UIElement const& rightControl) {
    muxc::Border card;
    card.Background(SurfaceFillBrush());
    card.BorderBrush(SurfaceStrokeBrush());
    card.BorderThickness({ 1, 1, 1, 1 });
    card.CornerRadius({ 8, 8, 8, 8 });
    card.Padding({ 16, 12, 16, 12 });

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
    t.FontWeight(winrt::Microsoft::UI::Text::FontWeights::Normal());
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

muxc::Border MakeSurfaceCard(mux::UIElement const& child) {
    muxc::Border card;
    card.Background(SurfaceFillBrush());
    card.BorderBrush(SurfaceStrokeBrush());
    card.BorderThickness({ 1, 1, 1, 1 });
    card.CornerRadius({ 8, 8, 8, 8 });
    card.Padding({ 16, 12, 16, 12 });
    card.Child(child);
    return card;
}

muxc::TextBlock MakeSectionHeader(const wchar_t* text) {
    muxc::TextBlock tb;
    tb.Text(text);
    tb.FontSize(13);
    tb.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
    tb.Opacity(0.75);
    tb.Margin({ 2, 4, 0, 2 });
    return tb;
}

muxc::NumberBox MakeCompactNum(const wchar_t* placeholder, double minV, double maxV, double step, double width) {
    muxc::NumberBox nb;
    if (placeholder) nb.PlaceholderText(placeholder);
    nb.Minimum(minV);
    nb.Maximum(maxV);
    nb.SmallChange(step);
    nb.Width(width);
    nb.SpinButtonPlacementMode(muxc::NumberBoxSpinButtonPlacementMode::Hidden);
    return nb;
}

} // namespace

AutoClickerView::AutoClickerView(
    ClickerConfig& config,
    winrt::Microsoft::UI::Dispatching::DispatcherQueue dispatcher,
    std::function<void()> onConfigChanged,
    std::function<void()> onStartStopClicked,
    std::function<void(std::function<void(std::wstring)>)> onRebindStartStop)
    : m_config(config)
    , m_dispatcher(std::move(dispatcher))
    , m_onConfigChanged(std::move(onConfigChanged))
    , m_onStartStopClicked(std::move(onStartStopClicked))
    , m_onRebindStartStop(std::move(onRebindStartStop)) {
    BuildUi();
    SyncFromConfig();
}

AutoClickerView::~AutoClickerView() {
    *m_alive = false;
}

mux::UIElement AutoClickerView::Root() const {
    return m_root;
}

void AutoClickerView::BuildUi() {
    m_root = muxc::StackPanel();
    m_root.Spacing(14);

    {
        muxc::StackPanel section;
        section.Spacing(4);
        section.Children().Append(MakeSectionHeader(L"Click speed"));

        muxc::StackPanel cardBody;
        cardBody.Spacing(10);

        // Simple default row: Clicks/sec + 4 plain presets
        muxc::StackPanel simpleRow;
        simpleRow.Orientation(muxc::Orientation::Horizontal);
        simpleRow.Spacing(8);
        simpleRow.VerticalAlignment(mux::VerticalAlignment::Center);

        m_cpsBox = MakeCompactNum(L"10", 0.01, 10000, 1, 78);
        m_cpsBox.ValueChanged([this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue()) || args.NewValue() <= 0.0) return;
            m_config.intervalMs = std::clamp(1000.0 / args.NewValue(), kMinIntervalMs, kMaxIntervalMs);
            m_syncing = true;
            SyncIntervalFieldsFromMs();
            m_syncing = false;
            NotifyConfigChanged();
        });

        muxc::TextBlock cpsLbl;
        cpsLbl.Text(L"clicks / sec");
        cpsLbl.FontSize(13);
        cpsLbl.Opacity(0.75);
        cpsLbl.Margin({ 0, 0, 6, 0 });
        cpsLbl.VerticalAlignment(mux::VerticalAlignment::Center);

        simpleRow.Children().Append(m_cpsBox);
        simpleRow.Children().Append(cpsLbl);

        struct SpeedPreset { const wchar_t* label; int cps; };
        for (auto p : { SpeedPreset{ L"Slow (1)", 1 }, SpeedPreset{ L"Normal (10)", 10 },
                        SpeedPreset{ L"Fast (30)", 30 }, SpeedPreset{ L"Turbo (100)", 100 } }) {
            muxc::Button b;
            b.Content(winrt::box_value(p.label));
            b.FontSize(12);
            b.Padding({ 10, 5, 10, 5 });
            b.CornerRadius({ 6, 6, 6, 6 });
            b.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(16, 255, 255, 255)));
            b.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(22, 255, 255, 255)));
            b.Click([this, cps = p.cps](auto&&, auto&&) {
                m_config.intervalMs = 1000.0 / static_cast<double>(cps);
                m_syncing = true;
                SyncIntervalFieldsFromMs();
                m_syncing = false;
                NotifyConfigChanged();
            });
            simpleRow.Children().Append(b);
        }

        cardBody.Children().Append(simpleRow);
        section.Children().Append(MakeSurfaceCard(cardBody));

        // Advanced speed expander: exact h/m/s/ms interval + speed cap + CPU test
        m_precisionExp = muxc::Expander();
        m_precisionExp.Header(winrt::box_value(L"Precision interval & speed cap"));
        m_precisionExp.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        m_precisionExp.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
        m_precisionExp.CornerRadius({ 8, 8, 8, 8 });
        m_precisionExp.IsExpanded(false);

        muxc::StackPanel advBody;
        advBody.Spacing(10);

        muxc::StackPanel row;
        row.Orientation(muxc::Orientation::Horizontal);
        row.Spacing(6);
        row.VerticalAlignment(mux::VerticalAlignment::Center);

        auto addUnit = [&](muxc::NumberBox& box, const wchar_t* unit, double maxV, double step, double w) {
            box = MakeCompactNum(L"0", 0, maxV, step, w);
            row.Children().Append(box);
            muxc::TextBlock lbl;
            lbl.Text(unit);
            lbl.FontSize(12);
            lbl.Opacity(0.6);
            lbl.Margin({ 0, 0, 6, 0 });
            lbl.VerticalAlignment(mux::VerticalAlignment::Center);
            row.Children().Append(lbl);
        };

        addUnit(m_hoursBox, L"h", 999, 1, 56);
        addUnit(m_minutesBox, L"m", 59, 1, 56);
        addUnit(m_secondsBox, L"s", 59, 1, 56);
        addUnit(m_msBox, L"ms", 999.9, 10, 74);

        auto onHms = [this](muxc::NumberBox const&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            ApplyHmsToConfig();
        };
        m_hoursBox.ValueChanged(onHms);
        m_minutesBox.ValueChanged(onHms);
        m_secondsBox.ValueChanged(onHms);
        m_msBox.ValueChanged(onHms);

        advBody.Children().Append(row);

        muxc::StackPanel capRow;
        capRow.Orientation(muxc::Orientation::Horizontal);
        capRow.Spacing(8);
        capRow.VerticalAlignment(mux::VerticalAlignment::Center);

        muxc::TextBlock capLbl;
        capLbl.Text(L"Speed cap:");
        capLbl.FontSize(12);
        capLbl.Opacity(0.7);
        capLbl.VerticalAlignment(mux::VerticalAlignment::Center);

        m_maxCapBox = MakeCompactNum(L"Off", 0, 5000, 10, 74);
        m_maxCapBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing) return;
            if (std::isnan(args.NewValue()) || args.NewValue() <= 0.0) {
                m_config.maxCpsCap = 0.0;
            } else {
                m_config.maxCpsCap = std::clamp(args.NewValue(), 1.0, 5000.0);
            }
            NotifyConfigChanged();
        });

        muxc::TextBlock capUnit;
        capUnit.Text(L"clicks/s");
        capUnit.FontSize(12);
        capUnit.Opacity(0.6);
        capUnit.VerticalAlignment(mux::VerticalAlignment::Center);

        m_recommendCapBtn = muxc::Button();
        m_recommendCapBtn.Content(winrt::box_value(L"Auto-test PC"));
        m_recommendCapBtn.FontSize(11);
        m_recommendCapBtn.Padding({ 10, 4, 10, 4 });
        m_recommendCapBtn.CornerRadius({ 6, 6, 6, 6 });
        m_recommendCapBtn.Click([this](auto&&, auto&&) {
            m_recommendCapBtn.IsEnabled(false);
            m_recommendCapBtn.Content(winrt::box_value(L"Testing..."));
            auto alive = m_alive;
            std::thread([this, alive]() {
                auto res = HighResTimer::BenchmarkRecommendedCps();
                m_dispatcher.TryEnqueue([this, alive, res]() {
                    if (!*alive) return;
                    m_config.maxCpsCap = res.recommendedCps;
                    m_config.intervalMs = 1000.0 / res.recommendedCps;
                    m_syncing = true;
                    m_maxCapBox.Value(res.recommendedCps);
                    SyncIntervalFieldsFromMs();
                    m_syncing = false;
                    m_recommendCapBtn.Content(winrt::box_value(L"Auto-test PC"));
                    m_recommendCapBtn.IsEnabled(true);
                    wchar_t hint[128]{};
                    swprintf_s(hint, L"Recommended: %.0f/s (%u cores, %.1f GHz)",
                        res.recommendedCps, res.physicalCores, res.maxGhz);
                    m_recommendHint.Text(hint);
                    NotifyConfigChanged();
                });
            }).detach();
        });

        m_recommendHint = muxc::TextBlock();
        m_recommendHint.FontSize(11);
        m_recommendHint.Opacity(0.6);
        m_recommendHint.VerticalAlignment(mux::VerticalAlignment::Center);

        capRow.Children().Append(capLbl);
        capRow.Children().Append(m_maxCapBox);
        capRow.Children().Append(capUnit);
        capRow.Children().Append(m_recommendCapBtn);
        capRow.Children().Append(m_recommendHint);
        advBody.Children().Append(capRow);

        m_precisionExp.Content(advBody);
        section.Children().Append(m_precisionExp);
        m_root.Children().Append(section);
    }

    {
        muxc::StackPanel section;
        section.Spacing(4);
        section.Children().Append(MakeSectionHeader(L"Options"));

        muxc::StackPanel btnTypeRow;
        btnTypeRow.Orientation(muxc::Orientation::Horizontal);
        btnTypeRow.Spacing(8);

        m_buttonCombo = muxc::ComboBox();
        m_buttonCombo.Width(120);
        for (auto s : { L"Left", L"Right", L"Middle", L"Side Back", L"Side Forward" })
            m_buttonCombo.Items().Append(winrt::box_value(s));
        m_buttonCombo.SelectionChanged([this](auto&&, auto&&) {
            if (m_syncing || m_buttonCombo.SelectedIndex() < 0) return;
            m_config.button = static_cast<MouseButton>(m_buttonCombo.SelectedIndex());
            NotifyConfigChanged();
        });

        m_actionCombo = muxc::ComboBox();
        m_actionCombo.Width(104);
        for (auto s : { L"Single", L"Double", L"Triple", L"Hold" })
            m_actionCombo.Items().Append(winrt::box_value(s));
        m_actionCombo.SelectionChanged([this](auto&&, auto&&) {
            if (m_syncing || m_actionCombo.SelectedIndex() < 0) return;
            m_config.action = static_cast<ClickAction>(m_actionCombo.SelectedIndex());
            NotifyConfigChanged();
        });

        btnTypeRow.Children().Append(m_buttonCombo);
        btnTypeRow.Children().Append(m_actionCombo);
        section.Children().Append(MakeSettingsRow(L"\uE962", L"Mouse button", L"Button and click type", btnTypeRow));

        // Row 2: Repeat
        muxc::StackPanel repRow;
        repRow.Orientation(muxc::Orientation::Horizontal);
        repRow.Spacing(8);

        m_repeatCombo = muxc::ComboBox();
        m_repeatCombo.Width(136);
        m_repeatCombo.Items().Append(winrt::box_value(L"Until stopped"));
        m_repeatCombo.Items().Append(winrt::box_value(L"Repeat times"));
        m_repeatCombo.Items().Append(winrt::box_value(L"Timed (sec)"));
        m_repeatCombo.SelectionChanged([this](auto&&, auto&&) {
            if (m_syncing || m_repeatCombo.SelectedIndex() < 0) return;
            m_config.repeatMode = static_cast<RepeatMode>(m_repeatCombo.SelectedIndex());
            UpdateVisibility();
            NotifyConfigChanged();
        });

        m_repeatCountBox = MakeCompactNum(L"100", 1, 10000000, 10, 74);
        m_repeatCountBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_config.repeatCount = std::max(1, static_cast<int32_t>(std::llround(args.NewValue())));
            NotifyConfigChanged();
        });

        m_repeatDurationBox = MakeCompactNum(L"10s", 0.5, 86400, 5, 74);
        m_repeatDurationBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_config.repeatDurationSec = std::max(0.5, args.NewValue());
            NotifyConfigChanged();
        });

        repRow.Children().Append(m_repeatCombo);
        repRow.Children().Append(m_repeatCountBox);
        repRow.Children().Append(m_repeatDurationBox);
        section.Children().Append(MakeSettingsRow(L"\uE8EE", L"Repeat", L"Stop condition", repRow));

        // Row 3: Cursor position
        muxc::StackPanel posCol;
        posCol.Spacing(8);

        muxc::StackPanel posRight;
        posRight.Orientation(muxc::Orientation::Horizontal);
        posRight.Spacing(8);

        m_targetCombo = muxc::ComboBox();
        m_targetCombo.Width(144);
        m_targetCombo.Items().Append(winrt::box_value(L"Current cursor"));
        m_targetCombo.Items().Append(winrt::box_value(L"Fixed location"));
        m_targetCombo.Items().Append(winrt::box_value(L"Multi-point"));
        m_targetCombo.SelectionChanged([this](auto&&, auto&&) {
            if (m_syncing || m_targetCombo.SelectedIndex() < 0) return;
            m_config.targetMode = static_cast<TargetMode>(m_targetCombo.SelectedIndex());
            UpdateVisibility();
            NotifyConfigChanged();
        });
        posRight.Children().Append(m_targetCombo);
        section.Children().Append(MakeSettingsRow(L"\uE81D", L"Cursor position", L"Where clicks land", posRight));

        // Fixed X/Y drawer (only visible when Fixed location selected)
        m_fixedPanel = muxc::StackPanel();
        m_fixedPanel.Orientation(muxc::Orientation::Horizontal);
        m_fixedPanel.Spacing(8);

        muxc::Button pickBtn;
        pickBtn.Content(winrt::box_value(L"Pick location"));
        pickBtn.Click([this](auto&&, auto&&) {
            auto alive = m_alive;
            PointPickerOverlay::PickPointAsync([this, alive](std::optional<std::pair<int32_t, int32_t>> pt) {
                if (!pt) return;
                m_dispatcher.TryEnqueue([this, alive, pt]() {
                    if (!*alive) return;
                    m_config.fixedX = pt->first;
                    m_config.fixedY = pt->second;
                    m_syncing = true;
                    m_fixedXBox.Value(pt->first);
                    m_fixedYBox.Value(pt->second);
                    m_syncing = false;
                    NotifyConfigChanged();
                });
            });
        });

        m_fixedXBox = MakeCompactNum(L"X", -32768, 32767, 1, 76);
        m_fixedXBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_config.fixedX = static_cast<int32_t>(std::llround(args.NewValue()));
            NotifyConfigChanged();
        });

        m_fixedYBox = MakeCompactNum(L"Y", -32768, 32767, 1, 76);
        m_fixedYBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_config.fixedY = static_cast<int32_t>(std::llround(args.NewValue()));
            NotifyConfigChanged();
        });

        m_fixedPanel.Children().Append(pickBtn);
        m_fixedPanel.Children().Append(m_fixedXBox);
        m_fixedPanel.Children().Append(m_fixedYBox);
        m_fixedCard = MakeSurfaceCard(m_fixedPanel);
        section.Children().Append(m_fixedCard);

        // Multi-point drawer (only visible when Multi-point selected)
        m_multiPanel = muxc::StackPanel();
        m_multiPanel.Spacing(6);

        muxc::StackPanel mpBtns;
        mpBtns.Orientation(muxc::Orientation::Horizontal);
        mpBtns.Spacing(6);

        muxc::Button addPt;
        addPt.Content(winrt::box_value(L"+ Pick point"));
        addPt.Click([this](auto&&, auto&&) {
            auto alive = m_alive;
            PointPickerOverlay::PickPointAsync([this, alive](std::optional<std::pair<int32_t, int32_t>> pt) {
                if (!pt) return;
                m_dispatcher.TryEnqueue([this, alive, pt]() {
                    if (!*alive) return;
                    ClickPoint cp;
                    cp.x = pt->first;
                    cp.y = pt->second;
                    cp.button = m_config.button;
                    cp.clickCount = 1;
                    cp.delayAfterMs = static_cast<int32_t>(std::clamp(m_config.intervalMs, 10.0, 60000.0));
                    m_config.multiPoints.push_back(cp);
                    RefreshMultiPointList();
                    NotifyConfigChanged();
                });
            });
        });

        muxc::Button clearPt;
        clearPt.Content(winrt::box_value(L"Clear"));
        clearPt.Click([this](auto&&, auto&&) {
            m_config.multiPoints.clear();
            RefreshMultiPointList();
            NotifyConfigChanged();
        });

        mpBtns.Children().Append(addPt);
        mpBtns.Children().Append(clearPt);

        m_multiList = muxc::ListView();
        m_multiList.MaxHeight(96);

        m_multiPanel.Children().Append(mpBtns);
        m_multiPanel.Children().Append(m_multiList);
        m_multiCard = MakeSurfaceCard(m_multiPanel);
        section.Children().Append(m_multiCard);

        // Row 4: Human-like timing (crystal-clear explanation right on the row)
        m_humanizeToggle = muxc::ToggleSwitch();
        m_humanizeToggle.OnContent(winrt::box_value(L"On"));
        m_humanizeToggle.OffContent(winrt::box_value(L"Off"));
        m_humanizeToggle.MinWidth(0);
        m_humanizeToggle.Toggled([this](auto&&, auto&&) {
            if (m_syncing) return;
            bool on = m_humanizeToggle.IsOn();
            m_config.pacing.enabled = on;
            m_config.pacing.driftEnabled = on;
            NotifyConfigChanged();
        });
        section.Children().Append(MakeSettingsRow(
            L"\uE77B",
            L"Human-like timing",
            L"Slightly varies click speed & position so clicks feel natural",
            m_humanizeToggle));

        // Row 5: More options (Trigger mode + Start delay) — collapsed by default
        muxc::Expander more;
        more.Header(winrt::box_value(L"Trigger & start delay"));
        more.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        more.HorizontalContentAlignment(mux::HorizontalAlignment::Stretch);
        more.CornerRadius({ 8, 8, 8, 8 });
        more.IsExpanded(false);

        muxc::StackPanel moreRow;
        moreRow.Orientation(muxc::Orientation::Horizontal);
        moreRow.Spacing(14);

        m_triggerCombo = muxc::ComboBox();
        m_triggerCombo.Header(winrt::box_value(L"Trigger mode"));
        m_triggerCombo.Width(130);
        m_triggerCombo.Items().Append(winrt::box_value(L"Toggle"));
        m_triggerCombo.Items().Append(winrt::box_value(L"Hold key"));
        m_triggerCombo.Items().Append(winrt::box_value(L"Burst"));
        m_triggerCombo.SelectionChanged([this](auto&&, auto&&) {
            if (m_syncing || m_triggerCombo.SelectedIndex() < 0) return;
            m_config.triggerMode = static_cast<TriggerMode>(m_triggerCombo.SelectedIndex());
            UpdateVisibility();
            NotifyConfigChanged();
        });

        m_burstCountBox = MakeCompactNum(L"10", 1, 10000, 5, 76);
        m_burstCountBox.Header(winrt::box_value(L"Burst count"));
        m_burstCountBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_config.burstCount = std::max(1, static_cast<int32_t>(std::llround(args.NewValue())));
            NotifyConfigChanged();
        });

        m_countdownBox = MakeCompactNum(L"0", 0, 60, 1, 86);
        m_countdownBox.Header(winrt::box_value(L"Start delay (s)"));
        m_countdownBox.ValueChanged([this](auto&&, muxc::NumberBoxValueChangedEventArgs const& args) {
            if (m_syncing || std::isnan(args.NewValue())) return;
            m_config.startCountdownSec = std::clamp(static_cast<int32_t>(std::llround(args.NewValue())), 0, 60);
            NotifyConfigChanged();
        });

        moreRow.Children().Append(m_triggerCombo);
        moreRow.Children().Append(m_burstCountBox);
        moreRow.Children().Append(m_countdownBox);
        more.Content(moreRow);
        section.Children().Append(more);

        m_root.Children().Append(section);
    }

    // Pre-flight summary right above Start/Stop
    m_summaryText = muxc::TextBlock();
    m_summaryText.FontSize(12);
    m_summaryText.Opacity(0.72);
    m_summaryText.HorizontalAlignment(mux::HorizontalAlignment::Center);
    m_root.Children().Append(m_summaryText);

    {
        muxc::Grid bar;
        bar.ColumnSpacing(8);
        muxc::ColumnDefinition b0, b1, b2;
        b0.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
        b1.Width(mux::GridLengthHelper::FromValueAndType(1, mux::GridUnitType::Star));
        b2.Width(mux::GridLengthHelper::Auto());
        bar.ColumnDefinitions().Append(b0);
        bar.ColumnDefinitions().Append(b1);
        bar.ColumnDefinitions().Append(b2);

        m_startBtn = muxc::Button();
        m_startBtn.Content(winrt::box_value(L"Start (" + m_hotkeyLabel + L")"));
        m_startBtn.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        m_startBtn.Padding({ 0, 11, 0, 11 });
        m_startBtn.FontSize(14);
        m_startBtn.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
        m_startBtn.CornerRadius({ 8, 8, 8, 8 });
        m_startBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(255, 26, 133, 214)));
        m_startBtn.Foreground(muxm::SolidColorBrush(winrt::Microsoft::UI::Colors::White()));
        m_startBtn.Click([this](auto&&, auto&&) { if (m_onStartStopClicked) m_onStartStopClicked(); });
        muxc::Grid::SetColumn(m_startBtn, 0);

        m_stopBtn = muxc::Button();
        m_stopBtn.Content(winrt::box_value(L"Stop (" + m_hotkeyLabel + L")"));
        m_stopBtn.HorizontalAlignment(mux::HorizontalAlignment::Stretch);
        m_stopBtn.Padding({ 0, 11, 0, 11 });
        m_stopBtn.FontSize(14);
        m_stopBtn.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
        m_stopBtn.CornerRadius({ 8, 8, 8, 8 });
        m_stopBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(24, 255, 255, 255)));
        m_stopBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(30, 255, 255, 255)));
        m_stopBtn.IsEnabled(false);
        m_stopBtn.Click([this](auto&&, auto&&) { if (m_onStartStopClicked) m_onStartStopClicked(); });
        muxc::Grid::SetColumn(m_stopBtn, 1);

        m_hotkeyBtn = muxc::Button();
        m_hotkeyBtn.Content(winrt::box_value(L"Hotkey"));
        m_hotkeyBtn.Padding({ 18, 11, 18, 11 });
        m_hotkeyBtn.FontSize(14);
        m_hotkeyBtn.CornerRadius({ 8, 8, 8, 8 });
        m_hotkeyBtn.Background(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(18, 255, 255, 255)));
        m_hotkeyBtn.BorderBrush(muxm::SolidColorBrush(winrt::Windows::UI::ColorHelper::FromArgb(24, 255, 255, 255)));
        m_hotkeyBtn.Click([this](auto&&, auto&&) {
            if (!m_onRebindStartStop) return;
            m_hotkeyBtn.Content(winrt::box_value(L"Press key..."));
            auto alive = m_alive;
            m_onRebindStartStop([this, alive](std::wstring newLabel) {
                if (!*alive) return;
                SetStartStopHotkeyText(newLabel);
                m_hotkeyBtn.Content(winrt::box_value(L"Hotkey"));
            });
        });
        muxc::Grid::SetColumn(m_hotkeyBtn, 2);

        bar.Children().Append(m_startBtn);
        bar.Children().Append(m_stopBtn);
        bar.Children().Append(m_hotkeyBtn);
        m_root.Children().Append(bar);
    }

    // Quiet footer stat line
    m_liveStatsText = muxc::TextBlock();
    m_liveStatsText.Text(L"0 clicks  \u2022  0.0 CPS");
    m_liveStatsText.FontSize(12);
    m_liveStatsText.Opacity(0.55);
    m_liveStatsText.HorizontalAlignment(mux::HorizontalAlignment::Center);
    m_root.Children().Append(m_liveStatsText);
}

void AutoClickerView::SyncFromConfig() {
    m_syncing = true;
    SyncIntervalFieldsFromMs();
    if (m_maxCapBox) {
        if (m_config.maxCpsCap <= 0.0) {
            m_maxCapBox.Value(std::numeric_limits<double>::quiet_NaN());
        } else {
            m_maxCapBox.Value(std::clamp(m_config.maxCpsCap, 1.0, 5000.0));
        }
    }
    m_buttonCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.button), 0, 4));
    m_actionCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.action), 0, 3));
    m_repeatCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.repeatMode), 0, 2));
    m_repeatCountBox.Value(std::max(1, m_config.repeatCount));
    m_repeatDurationBox.Value(std::max(0.5, m_config.repeatDurationSec));
    m_targetCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.targetMode), 0, 2));
    m_fixedXBox.Value(m_config.fixedX);
    m_fixedYBox.Value(m_config.fixedY);
    m_humanizeToggle.IsOn(m_config.pacing.enabled);
    m_triggerCombo.SelectedIndex(std::clamp(static_cast<int>(m_config.triggerMode), 0, 2));
    m_burstCountBox.Value(std::max(1, m_config.burstCount));
    m_countdownBox.Value(std::clamp(m_config.startCountdownSec, 0, 60));
    RefreshMultiPointList();
    UpdateVisibility();
    if (m_precisionExp && (m_config.intervalMs >= 1000.0 || m_config.maxCpsCap > 0.0)) {
        m_precisionExp.IsExpanded(true);
    }
    UpdateSummary();
    m_syncing = false;
}

void AutoClickerView::SyncIntervalFieldsFromMs() {
    if (m_config.intervalMs <= 0.0) {
        m_hoursBox.Value(0.0);
        m_minutesBox.Value(0.0);
        m_secondsBox.Value(0.0);
        m_msBox.Value(0.0);
        m_cpsBox.Value(std::numeric_limits<double>::quiet_NaN());
        m_cpsBox.PlaceholderText(L"Max");
        return;
    }
    m_cpsBox.PlaceholderText(L"10");
    double total = std::clamp(m_config.intervalMs, 0.05, kMaxIntervalMs);
    int64_t whole = static_cast<int64_t>(std::floor(total));
    double frac = total - static_cast<double>(whole);
    int64_t h = whole / 3600000; whole %= 3600000;
    int64_t m = whole / 60000;   whole %= 60000;
    int64_t s = whole / 1000;    whole %= 1000;
    double ms = std::round((static_cast<double>(whole) + frac) * 10.0) / 10.0;

    m_hoursBox.Value(static_cast<double>(h));
    m_minutesBox.Value(static_cast<double>(m));
    m_secondsBox.Value(static_cast<double>(s));
    m_msBox.Value(ms);
    m_cpsBox.Value(std::round((1000.0 / total) * 100.0) / 100.0);
}

void AutoClickerView::ApplyHmsToConfig() {
    double h = std::isnan(m_hoursBox.Value()) ? 0.0 : std::max(0.0, m_hoursBox.Value());
    double m = std::isnan(m_minutesBox.Value()) ? 0.0 : std::max(0.0, m_minutesBox.Value());
    double s = std::isnan(m_secondsBox.Value()) ? 0.0 : std::max(0.0, m_secondsBox.Value());
    double ms = std::isnan(m_msBox.Value()) ? 0.0 : std::max(0.0, m_msBox.Value());
    double total = ((h * 3600.0) + (m * 60.0) + s) * 1000.0 + ms;
    m_config.intervalMs = std::clamp(total, 0.0, kMaxIntervalMs);
    m_syncing = true;
    if (m_config.intervalMs <= 0.0) {
        m_cpsBox.Value(std::numeric_limits<double>::quiet_NaN());
        m_cpsBox.PlaceholderText(L"Max");
    } else {
        m_cpsBox.PlaceholderText(L"10");
        m_cpsBox.Value(std::round((1000.0 / m_config.intervalMs) * 100.0) / 100.0);
    }
    m_syncing = false;
    NotifyConfigChanged();
}

void AutoClickerView::UpdateVisibility() {
    m_repeatCountBox.Visibility(m_config.repeatMode == RepeatMode::Count ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    m_repeatDurationBox.Visibility(m_config.repeatMode == RepeatMode::Duration ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    if (m_fixedCard) {
        m_fixedCard.Visibility(m_config.targetMode == TargetMode::FixedPoint ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    }
    if (m_multiCard) {
        m_multiCard.Visibility(m_config.targetMode == TargetMode::MultiPoint ? mux::Visibility::Visible : mux::Visibility::Collapsed);
    }
    m_burstCountBox.Visibility(m_config.triggerMode == TriggerMode::Burst ? mux::Visibility::Visible : mux::Visibility::Collapsed);
}

void AutoClickerView::RefreshMultiPointList() {
    m_multiList.Items().Clear();
    for (size_t i = 0; i < m_config.multiPoints.size(); ++i) {
        const auto& p = m_config.multiPoints[i];
        wchar_t buf[96]{};
        swprintf_s(buf, L"#%zu  (%d, %d)  %s  %dms", i + 1, p.x, p.y, ToString(p.button), p.delayAfterMs);
        m_multiList.Items().Append(winrt::box_value(buf));
    }
}

void AutoClickerView::SetStartStopHotkeyText(const std::wstring& hotkeyText) {
    m_hotkeyLabel = hotkeyText.empty() ? L"Unbound" : hotkeyText;
    if (m_startBtn) m_startBtn.Content(winrt::box_value(L"Start (" + m_hotkeyLabel + L")"));
    if (m_stopBtn) m_stopBtn.Content(winrt::box_value(L"Stop (" + m_hotkeyLabel + L")"));
    UpdateSummary();
}

void AutoClickerView::UpdateSummary() {
    if (!m_summaryText) return;
    const wchar_t* btnNames[] = { L"Left", L"Right", L"Middle", L"Side Back", L"Side Forward" };
    const wchar_t* actNames[] = { L"Single", L"Double", L"Triple", L"Hold" };
    int bi = std::clamp(static_cast<int>(m_config.button), 0, 4);
    int ai = std::clamp(static_cast<int>(m_config.action), 0, 3);

    wchar_t speedBuf[48]{};
    if (m_config.intervalMs <= 0.0) {
        wcscpy_s(speedBuf, L"Max speed");
    } else if (m_config.intervalMs >= 1000.0) {
        swprintf_s(speedBuf, L"Every %.1fs", m_config.intervalMs / 1000.0);
    } else {
        double cps = 1000.0 / m_config.intervalMs;
        swprintf_s(speedBuf, L"%.0f/sec", cps);
    }

    std::wstring target;
    if (m_config.targetMode == TargetMode::FollowCursor) {
        target = L"At cursor";
    } else if (m_config.targetMode == TargetMode::FixedPoint) {
        target = L"Fixed (" + std::to_wstring(m_config.fixedX) + L", " + std::to_wstring(m_config.fixedY) + L")";
    } else {
        target = L"Multi (" + std::to_wstring(m_config.multiPoints.size()) + L" pts)";
    }

    std::wstring rep;
    if (m_config.repeatMode == RepeatMode::UntilStopped) {
        rep = L"Until stopped";
    } else if (m_config.repeatMode == RepeatMode::Count) {
        rep = std::to_wstring(m_config.repeatCount) + L" times";
    } else {
        rep = std::to_wstring(static_cast<int>(std::llround(m_config.repeatDurationSec))) + L"s";
    }

    m_summaryText.Text(
        m_hotkeyLabel + L": " + btnNames[bi] + L" " + actNames[ai] +
        L"  \u00B7  " + speedBuf + L"  \u00B7  " + target + L"  \u00B7  " + rep);
}

void AutoClickerView::UpdateLiveStats(const LiveStats& stats) {
    if (!m_startBtn || !m_stopBtn || !m_liveStatsText) return;
    const bool active = stats.state == EngineState::Clicking || stats.state == EngineState::Countdown || stats.state == EngineState::PausedFocus;
    if (active != m_lastActive) {
        m_lastActive = active;
        m_startBtn.IsEnabled(!active);
        m_stopBtn.IsEnabled(active);
    }

    if (stats.state == EngineState::Countdown) {
        if (stats.countdownRemaining != m_lastDisplayedCountdown) {
            m_lastDisplayedCountdown = stats.countdownRemaining;
            wchar_t buf[64]{};
            swprintf_s(buf, L"Starting in %ds...", stats.countdownRemaining);
            m_liveStatsText.Text(buf);
        }
        return;
    }

    m_lastDisplayedCountdown = -1;
    if (stats.clickCount == m_lastDisplayedClicks && !active) {
        return;
    }
    m_lastDisplayedClicks = stats.clickCount;

    wchar_t buf[96]{};
    swprintf_s(buf, L"%llu clicks  \u2022  %.1f CPS", static_cast<unsigned long long>(stats.clickCount), stats.actualCps);
    m_liveStatsText.Text(buf);
}

void AutoClickerView::NotifyConfigChanged() {
    UpdateSummary();
    if (m_onConfigChanged) m_onConfigChanged();
}

} // namespace bp::ui
