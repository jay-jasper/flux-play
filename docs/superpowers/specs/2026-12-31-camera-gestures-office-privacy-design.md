# 摄像头手势控制与办公模式隐私处理设计文档

- **日期**：2026-12-31
- **方案**：方案 A — macOS 原生 Apple Vision + AVFoundation（Objective-C ARC 编译桥接，零模型体积、离线 Apple Neural Engine 运行、跨平台非 macOS 安全降级）
- **目标**：实现一套完整的**办公摸鱼隐私保护层**（防共享屏幕穿帮、一键逼真工作界面伪装、窗口透明度、鼠标移出自动模糊、无痕办公）与**本地离线摄像头 AI 交互**（5 种隔空手势控播 + 背后多人防窥自动切伪装）。

---

## 1. 整体架构

```
ext/fluxplay-native/
├── build.rs                       # macOS 下用 cc 编译 native/macos_privacy_vision.m 并链接框架
├── native/
│   └── macos_privacy_vision.m     # AVFoundation + Vision (HandPose + FaceRectangles) + AppKit (NSWindow)
└── src/
    ├── privacy.rs                 # 跨平台 Rust 封装 + 线程安全 VisionEvent 队列
    └── lib.rs                     # 暴露 set_screen_capture_hidden / set_window_alpha / set_window_title / vision_start / vision_stop / vision_poll

src/
├── stores/office.ts               # 办公模式状态、伪装开关、透明度、无痕标记、摄像头手势与防窥事件分发
├── components/DisguiseOverlay.tsx # 逼真的「工作笔记 / 日志终端」一键伪装全屏覆盖层
├── utils/keys.ts                  # 绑定 Cmd+Shift+W 一键伪装、Cmd+Shift+O 切换办公模式
├── screens/SettingsScreen.tsx     # 设置 → 通用/办公隐私 完整配置面板（含手势说明与一键开关）
└── App.tsx                        # 挂载 DisguiseOverlay 与 Hover Peek 移出模糊/降透明度
```

---

## 2. 原生层设计（macOS AppKit + AVFoundation + Vision）

### 2.1 窗口级隐私 API
- `flux_macos_set_screen_capture_hidden(bool hidden)`：主线程遍历 `NSApp.windows`，设置 `win.sharingType = hidden ? NSWindowSharingNone : NSWindowSharingReadOnly`。开启后在腾讯会议、飞书、Zoom、系统录屏中窗口完全不可见。
- `flux_macos_set_window_alpha(double alpha)`：主线程设置窗口透明度（钳制在 `0.25 ~ 1.0`）。
- `flux_macos_set_window_title(const char *title)`：主线程设置窗口标题（办公模式下改为 `Workspace — Notes`）。

### 2.2 摄像头 Vision 引擎（离线、低功耗、无画面落盘）
- 在串行低优先级队列 `QOS_CLASS_UTILITY` 以 ~8 FPS（125ms 节流）处理帧，帧数据仅在内存过一遍 Vision 请求后立即释放，**绝不保存、绝不上传**。
- **背后防窥（`VNDetectFaceRectanglesRequest`）**：连续 2 帧检测到 `faces.count >= 2` 且距上次触发超过 4 秒 → 上报 `peek` 事件。
- **手势识别（`VNDetectHumanHandPoseRequest`）**：
  - 通过拇指、食指、中指、无名指、小指的 Tip 与 PIP/MCP 关节相对手腕的距离比判断伸直/弯曲状态；
  - 静态手势需连续稳定保持 ≥3 帧（~375ms）且冷却 1.2s，避免误触发：
    - ✋ `palm`（4~5 指伸直）→ 播放 / 暂停
    - ✌️ `peace`（食指 + 中指伸直，其余弯曲）→ 静音 / 取消静音
    - ✊ `fist`（4 指全部弯曲）→ 一键切换伪装模式
    - 👍 `thumb_up`（拇指明显高于掌心且其余 4 指弯曲）→ 收藏当前视频
  - 动态手势（手腕/食指在 450ms 内纵向位移 > 0.22）：
    - 👆 `swipe_up` → 上一集 / 上一个视频
    - 👇 `swipe_down` → 下一集 / 下一个视频
- 关闭开关时立刻调用 `AVCaptureSession.stopRunning()`，释放硬件摄像头并熄灭指示灯。

---

## 3. 前端办公模式与隐私闭环

1. **一键伪装模式（`Cmd+Shift+W` / 握拳手势 / 背后有人自动触发）**：
   - 自动暂停正在播放的视频/直播/音频并静音；
   - 全屏覆盖 `DisguiseOverlay`（逼真的浅色/深色自适应「项目架构文档 + 终端编译日志」工作界面），再按 `Cmd+Shift+W` 或点击右下角隐蔽按钮即可秒恢复原画面。
2. **办公模式开关（`Cmd+Shift+O`）**：
   - 自动套用用户设定的防录屏隐藏、窗口透明度、伪装窗口标题（`Workspace`），并暂时跳过观看历史与搜索历史写入。
3. **鼠标移出自动隐身（Hover Peek）**：
   - 开启后鼠标离开窗口自动将内容透明度降至 22%（或微模糊），鼠标移回窗口瞬间恢复 100% 清晰。
4. **设置面板**：
   - 在 `SettingsScreen.tsx` 的「通用」页新增 **「办公隐私与摄像头手势」** 分组，提供全部开关、透明度快捷档位（40% / 60% / 80% / 100%）、手势对照表及当前摄像头运行状态。
