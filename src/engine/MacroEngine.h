#pragma once

#include "core/Types.h"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

#include <atomic>
#include <condition_variable>
#include <functional>
#include <mutex>
#include <thread>
#include <vector>

namespace bp {

// Records low-level mouse/keyboard macros and plays them back with high-resolution timing.
class MacroEngine {
public:
    MacroEngine();
    ~MacroEngine();

    MacroEngine(const MacroEngine&) = delete;
    MacroEngine& operator=(const MacroEngine&) = delete;
    MacroEngine(MacroEngine&&) = delete;
    MacroEngine& operator=(MacroEngine&&) = delete;

    void SetSelfWindows(HWND mainHwnd, HWND hudHwnd = nullptr);
    void SetRecordHotkeyVk(uint32_t vkCode) noexcept;
    void SetStatsCallback(std::function<void(LiveStats)> cb);
    void SetStepRecordedCallback(std::function<void(const MacroStep&)> cb);

    bool StartRecording(const MacroRecordFilters& filters);
    std::vector<MacroStep> StopRecording();
    bool IsRecording() const;

    void StartPlayback(const MacroDocument& doc, const SafetyConfig& safety);
    void StopPlayback();
    void RequestStopFast() noexcept;
    bool IsPlaying() const;

    LiveStats GetStats() const;

private:
    void RecordLoop();
    void PlaybackLoop();
    void JoinFinishedRecordLocked();
    void JoinFinishedPlaybackLocked();
    void StopRecordingLocked(std::vector<MacroStep>* outSteps);
    void StopPlaybackLocked();
    void PublishStats(const LiveStats& stats, bool force);

    bool IsSelfWindowPoint(POINT pt) const;
    void AppendRecordedStep(MacroStep step);
    void HandleMouseHook(WPARAM wParam, const MSLLHOOKSTRUCT* ms);
    void HandleKeyboardHook(WPARAM wParam, const KBDLLHOOKSTRUCT* kb);

    static LRESULT CALLBACK LowLevelMouseProc(int nCode, WPARAM wParam, LPARAM lParam);
    static LRESULT CALLBACK LowLevelKeyboardProc(int nCode, WPARAM wParam, LPARAM lParam);
    static std::atomic<MacroEngine*> s_activeRecorder;

    std::atomic<HWND> m_mainHwnd{ nullptr };
    std::atomic<HWND> m_hudHwnd{ nullptr };
    std::atomic<uint32_t> m_ignoreRecordVk{ 0x76 }; // Default VK_F7

    std::function<void(LiveStats)> m_statsCallback;
    std::function<void(const MacroStep&)> m_stepRecordedCallback;
    mutable std::mutex m_callbackMutex;

    LiveStats m_stats{};
    mutable std::mutex m_statsMutex;
    double m_lastStatsEmitMs = 0.0;

    // Recording state
    std::mutex m_recordLifecycleMutex;
    std::thread m_recordThread;
    std::atomic<DWORD> m_recordThreadId{ 0 };
    std::atomic<bool> m_recording{ false };
    std::atomic<bool> m_recordStopRequested{ false };
    MacroRecordFilters m_recordFilters{};
    std::vector<MacroStep> m_recordedSteps;
    mutable std::mutex m_recordDataMutex;
    double m_lastEventMs = 0.0;
    double m_lastMoveMs = 0.0;
    HHOOK m_mouseHook = nullptr;
    HHOOK m_keyboardHook = nullptr;
    std::atomic<bool> m_hookReady{ false };
    bool m_hookInitSucceeded = false;
    std::mutex m_hookReadyMutex;
    std::condition_variable m_hookReadyCv;

    // Playback state
    std::mutex m_playbackLifecycleMutex;
    std::thread m_playbackThread;
    std::atomic<bool> m_playing{ false };
    std::atomic<bool> m_playbackStopRequested{ false };
    MacroDocument m_playbackDoc{};
    SafetyConfig m_playbackSafety{};
    std::mutex m_playbackDataMutex;
};

} // namespace bp
