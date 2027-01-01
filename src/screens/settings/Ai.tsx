import { View } from "nsh";
import { Input } from "nsh/base";
import * as ai from "../../stores/ai";
import { go } from "../../stores/app";
import * as study from "../../stores/study";
import { FIELD, SecretField, Tabs, TextButton } from "../../ui/kit";
import { Fields, Group, Row } from "./parts";

/** The preset that is in use; empty for an address of one's own. */
const chosen = (all: ai.AiPreset[], url: string) => all.find((p) => p.baseUrl === url)?.id ?? "";
const choices = (all: ai.AiPreset[]) => all.map((p) => ({ value: p.id, title: p.name }));

export function Ai() {
  return (
    <>
      <Group title="AI 模型" note="用来逐句讲解字幕、翻译、总结和口语陪练。选一家，填上它的 Key；本地 Ollama 不用 Key。">
        <Fields>
          <Tabs items={choices(ai.AI_PRESETS)} value={chosen(ai.AI_PRESETS, ai.aiBaseUrl())} onChange={(id) => ai.applyAiPreset(ai.AI_PRESETS.find((p) => p.id === id)!)} />
          <View class="flex-row items-center gap-2">
            <SecretField label="AI API Key" placeholder="API Key" value={ai.aiApiKey()} onChange={(v) => ai.aiApiKey.set(v)} />
            <TextButton kind="primary" label="保存 AI 配置" shown="保存" onPress={() => ai.saveAiConfig(ai.aiBaseUrl(), ai.aiApiKey(), ai.aiModel())} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="AI Base URL" placeholder="接口地址，如 https://api.deepseek.com/v1" value={ai.aiBaseUrl()} onChange={(e) => ai.aiBaseUrl.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="AI 模型名" placeholder="模型名，如 deepseek-chat" value={ai.aiModel()} onChange={(e) => ai.aiModel.set(e.value)} />
          </View>
        </Fields>
      </Group>
      <Group title="语音识别" note="给没有字幕的视频听写出字幕（Whisper）。">
        <Fields>
          <Tabs items={choices(ai.WHISPER_PRESETS)} value={chosen(ai.WHISPER_PRESETS, ai.whisperUrl())} onChange={(id) => ai.applyWhisperPreset(ai.WHISPER_PRESETS.find((p) => p.id === id)!)} />
          <View class="flex-row items-center gap-2">
            <SecretField label="Whisper Key" placeholder="API Key，本地的不用填" value={ai.whisperKey()} onChange={(v) => ai.whisperKey.set(v)} />
            <Input class={FIELD} accessibilityLabel="识别语言" placeholder="语言代码：ja、en、ko，不填就自动" value={ai.whisperLang()} onChange={(e) => ai.whisperLang.set(e.value)} />
            <TextButton kind="primary" label="保存 Whisper" shown="保存" onPress={() => ai.saveWhisperConfig(ai.whisperUrl(), ai.whisperKey(), ai.whisperModel(), ai.whisperLang())} />
          </View>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="Whisper 接口地址" placeholder="接口地址" value={ai.whisperUrl()} onChange={(e) => ai.whisperUrl.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="Whisper 模型" placeholder="模型名，如 whisper-large-v3-turbo" value={ai.whisperModel()} onChange={(e) => ai.whisperModel.set(e.value)} />
          </View>
        </Fields>
      </Group>
      <Group title="Anki" note="把生词卡送进 Anki，要先装 AnkiConnect 插件。">
        <Fields>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="AnkiConnect 地址" placeholder="AnkiConnect 地址（默认 http://127.0.0.1:8765）" value={study.ankiUrl()} onChange={(e) => study.ankiUrl.set(e.value)} />
            <Input class={FIELD} accessibilityLabel="Anki 牌组名" placeholder="牌组名（默认 FluxPlay）" value={study.ankiDeck()} onChange={(e) => study.ankiDeck.set(e.value)} />
            <TextButton label="保存 Anki" shown="保存" onPress={() => study.saveAnkiConfig(study.ankiUrl(), study.ankiDeck())} />
          </View>
        </Fields>
      </Group>
      <Group>
        <Row first title="学习中心" hint="复习生词、口语陪练、成长报告">
          <TextButton icon="cap" label="打开学习中心" shown="打开" onPress={() => go("study")} />
        </Row>
      </Group>
    </>
  );
}
