import { List, Text, View, signal } from "nsh";
import { Input } from "nsh/base";
import { api } from "../../bridge/engine";
import { RuleActions, RuleAdder, RuleRow, SiteChoices } from "../../components/AnimeSources";
import { save, saved, say } from "../../stores/app";
import { loadRules, removeAllRules, rules } from "../../stores/rules";
import { FIELD, SecretField, TextButton } from "../../ui/kit";
import { openRules } from "../SourcesScreen";
import { Fields, Group, Row, Sure, attempt, told } from "./parts";

/** The same sources as in 我的片源 and beside every anime. */
export function Sources() {
  void loadRules();
  const danmuApi = signal(saved("danmaku_api") || "");
  const bgmToken = signal(saved("bangumi_token") || "");
  const rdToken = signal(told(() => api.getSetting("debrid_rd_token") ?? "", ""));
  const tbToken = signal(told(() => api.getSetting("debrid_tb_token") ?? "", ""));
  return (
    <>
      <Group title="正版网站">
        <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18, paddingBottom: 4 }}>添加后会出现在每部动漫的片源里，在应用内打开它的搜索。能不能看以各网站的规定为准。</Text>
        <SiteChoices />
      </Group>
      <Group title="自己添加">
        <View style={{ paddingTop: 4, paddingBottom: 16 }}><RuleAdder /></View>
      </Group>
      {() => rules().length > 0 ? (
        <Group title={`已添加的片源 ${rules().length}`}>
          <RuleActions note="追番和搜索会一起找启用的片源" />
          <List style={{ height: Math.min(8, rules().length) * 57, marginVertical: 8 }} each={rules()} keyExtractor={(r) => r.name} estimatedItemSize={56}>
            {(r) => <View>{() => <RuleRow of={r()} />}</View>}
          </List>
          <View class="flex-row justify-end border-t border-border" style={{ paddingVertical: 12 }}>
            <Sure label="全部移除" confirm="确定移除" onPress={() => void removeAllRules()} />
          </View>
        </Group>
      ) : null}
      <Group title="弹幕和追番进度" note="当 B 站无弹幕时自动回退到弹弹play 兼容接口；绑定 Bangumi Personal Access Token 后看满 85% 自动同步已看进度（点格子）。">
        <Fields>
          <View class="flex-row items-center gap-2">
            <Input class={FIELD} accessibilityLabel="弹幕接口地址" placeholder="弹弹play 兼容弹幕源地址（如 https://api.dandanplay.net）" value={danmuApi()} onChange={(e) => danmuApi.set(e.value)} />
            <TextButton label="保存弹幕接口" shown="保存" onPress={() => (save("danmaku_api", danmuApi().trim()), say(danmuApi().trim() ? "弹幕接口已保存" : "已恢复默认弹幕"))} />
          </View>
          <View class="flex-row items-center gap-2">
            <SecretField label="Bangumi Token" placeholder="Bangumi Access Token（next.bgm.tv/demo/access-token 获取）" value={bgmToken()} onChange={(v) => bgmToken.set(v)} />
            <TextButton label="保存 Bangumi Token" shown="保存" onPress={() => (save("bangumi_token", bgmToken().trim()), say(bgmToken().trim() ? "Bangumi 同步已启用" : "已关闭 Bangumi 同步"))} />
          </View>
        </Fields>
      </Group>
      <Group title="Debrid 云端加速" note="配置 Real-Debrid 或 TorBox 密钥后，磁力源将优先转为云端高速直链秒播；未命中时自动无缝回退内置本地 BT 引擎。">
        <Fields>
          <View class="flex-row items-center gap-2">
            <SecretField label="Real-Debrid Token" placeholder="Real-Debrid API Token（留空不用）" value={rdToken()} onChange={(v) => rdToken.set(v)} />
            <TextButton label="保存 Real-Debrid" shown="保存" onPress={() => attempt(() => api.setSetting("debrid_rd_token", rdToken().trim()), rdToken().trim() ? "Real-Debrid 已启用" : "已停用 Real-Debrid")} />
          </View>
          <View class="flex-row items-center gap-2">
            <SecretField label="TorBox Key" placeholder="TorBox API Key（留空不用）" value={tbToken()} onChange={(v) => tbToken.set(v)} />
            <TextButton label="保存 TorBox" shown="保存" onPress={() => attempt(() => api.setSetting("debrid_tb_token", tbToken().trim()), tbToken().trim() ? "TorBox 已启用" : "已停用 TorBox")} />
          </View>
        </Fields>
      </Group>
      <Group>
        <Row first title="规则调试器" hint="给自己写规则的人：看一条提取表达式在网页上取到什么。在“我的片源”里。">
          <TextButton label="打开规则调试器" shown="打开" onPress={openRules} />
        </Row>
      </Group>
    </>
  );
}
