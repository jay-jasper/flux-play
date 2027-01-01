import { View, platform } from "nsh";
import * as office from "../../stores/office";
import { TextButton } from "../../ui/kit";
import { Group, Pick, Row, SwitchRow } from "./parts";

const SKINS = [
  { value: "notes", title: "笔记" },
  { value: "terminal", title: "终端" },
  { value: "spreadsheet", title: "报表" },
  { value: "json", title: "JSON" },
];
const ALPHAS = [0.4, 0.6, 0.8, 1];

/** What keeps the app out of sight at work; what this system cannot do is not there. */
export function Privacy() {
  const can = office.support;
  const { disguise, office: quiet, through } = office.HOTKEYS;
  return (
    <>
      <Group title="一键隐藏">
        <SwitchRow first title="办公隐私模式" hint={`${office.hotkeyName(quiet)}。会议共享里看不到窗口，不写历史，换掉窗口标题，音量不超过 25%`} on={office.officeMode()} onChange={() => office.toggleOfficeMode()} />
        <Row title="伪装成工作界面" hint={`${office.hotkeyName(disguise)}。立刻静音暂停，换成看起来像在工作的界面`}>
          <View class="flex-row" style={{ gap: 8 }}>
            <Pick label="伪装成什么" items={SKINS} value={office.disguiseSkin()} onChange={(v) => office.setDisguiseSkin(v as office.DisguiseSkin)} />
            <TextButton label="立即伪装" onPress={office.toggleDisguise} />
          </View>
        </Row>
        <SwitchRow
          title="在别的软件里也能用快捷键"
          hint={`打开后，不用先切回来：${office.hotkeyName(disguise)} 伪装，${office.hotkeyName(quiet)} 办公模式，${office.hotkeyName(through)} 鼠标穿透`}
          on={office.globalKeys()}
          onChange={(on) => void office.setGlobalKeys(on)}
        />
      </Group>
      <Group title="自动保护">
        {can().capture ? <SwitchRow first title="会议软件自动隐形" hint="Zoom、腾讯会议、飞书、Teams 或 OBS 运行时，共享屏幕里看不到窗口；关掉它们就恢复" on={office.meetingAutoHide()} onChange={office.setMeetingAutoHide} /> : null}
        <SwitchRow first={!can().capture} title="窗口失焦自动伪装" hint="切到别的软件时暂停，并换成工作界面" on={office.blurAutoStealth()} onChange={office.setBlurAutoStealth} />
        {can().guards ? <SwitchRow title="耳机断开自动静音暂停" hint="蓝牙耳机断连或拔出耳机、声音要外放时立刻暂停" on={office.audioDisconnectGuard()} onChange={office.setAudioDisconnectGuard} /> : null}
        <SwitchRow title="无痕办公" hint="打开期间不写观看历史和搜索记录" on={office.incognito()} onChange={office.setIncognito} />
      </Group>
      <Group title="窗口">
        {can().capture ? <SwitchRow first title="防共享屏幕隐形" hint="共享整个屏幕或录屏时看不到这个窗口" on={office.screenShareHidden()} onChange={office.setScreenShareHidden} /> : null}
        {can().dock ? <SwitchRow title="隐藏 Dock 栏与调度中心" hint={platform.os === "windows" ? "从任务栏和 Win+Tab 里消失，从右下角的托盘图标找回" : "从 Dock、调度中心和 ⌘Tab 里消失，从菜单栏图标找回"} on={office.dockHidden()} onChange={(on) => office.setDockHidden(on)} /> : null}
        {can().click_through ? <SwitchRow title="窗口鼠标穿透" hint={`${office.hotkeyName(through)}。点击落到下面的窗口上，从${platform.os === "macos" ? "菜单栏" : "托盘"}图标恢复`} on={office.clickThrough()} onChange={office.setClickThrough} /> : null}
        {can().opacity ? <SwitchRow title="鼠标移出自动半透明" hint="鼠标离开窗口时只剩 25%，移回来恢复" on={office.hoverPeek()} onChange={office.setHoverPeek} /> : null}
        {can().opacity ? (
          <Row title="窗口透明度">
            <Pick
              label="窗口透明度"
              items={ALPHAS.map((v) => ({ value: String(v), title: `${Math.round(v * 100)}%` }))}
              value={String(ALPHAS.reduce((a, b) => (Math.abs(b - office.windowOpacity()) < Math.abs(a - office.windowOpacity()) ? b : a)))}
              onChange={(v) => office.setWindowOpacity(Number(v))}
            />
          </Row>
        ) : null}
        <SwitchRow title="纯听剧字幕条" hint="不显示画面，只留一行字幕和进度条，适合边工作边听" on={office.subtitleOnly()} onChange={office.setSubtitleOnly} />
      </Group>
      {can().camera ? (
        <Group title="摄像头（只在本机识别，不录像不上传）">
          <SwitchRow first title="摄像头隔空手势" hint="手掌：暂停或播放；食指上下：切集；比耶：静音；拇指：收藏；握拳：伪装" on={office.cameraGestures()} onChange={(on) => void office.setCameraGestures(on)} />
          <SwitchRow title="背后多人防窥守护" hint={office.cameraRunning() ? "摄像头正在运行。看到第二张人脸就暂停并伪装" : "看到第二张人脸时换成工作界面"} on={office.faceGuard()} onChange={(on) => void office.setFaceGuard(on)} />
        </Group>
      ) : null}
    </>
  );
}
