import { Text, View, signal } from "nsh";
import { Input } from "nsh/base";
import { FileDialog } from "nsh/desktop";
import { api, message } from "../../bridge/engine";
import { say } from "../../stores/app";
import { reloadSaved } from "../../stores/settings";
import * as cloudSync from "../../stores/sync";
import * as tracker from "../../stores/tracker";
import { FIELD, SecretField, Tabs, TextButton, Toggle } from "../../ui/kit";
import { Fields, Group, Row, SwitchRow } from "./parts";

const BACKUP = [{ name: "FluxPlay 备份", extensions: ["json"] }];

async function backUp(withSecrets: boolean) {
  try {
    const file = await FileDialog.saveFile({ title: "导出备份", fileName: `FluxPlay 备份 ${new Date().toISOString().slice(0, 10)}.json`, filters: BACKUP });
    if (!file) return;
    api.exportData(file, withSecrets);
    say(withSecrets ? "备份已导出，里面有密钥，请收好这个文件" : "备份已导出，不含密钥和密码");
  } catch (e) {
    say(message(e));
  }
}

async function takeBack() {
  try {
    const file = await FileDialog.openFile({ title: "导入备份", filters: BACKUP });
    if (!file) return;
    const [seen, kept] = api.importData(file);
    await reloadSaved();
    say(`已导入：新增 ${seen} 条历史、${kept} 个收藏`);
  } catch (e) {
    say(message(e));
  }
}

const KINDS = [{ value: "webdav", title: "WebDAV" }, { value: "gist", title: "GitHub Gist" }] as const;

export function Sync() {
  const secrets = signal(false);
  const dav = () => cloudSync.syncKind() === "webdav";
  return (
    <>
      <Group title="云同步" note="把片源规则、生词本、学习打卡和追番进度同步到你自己的 WebDAV（坚果云、Alist、NAS）或私有 GitHub Gist。文件不加密，所以不放密钥、Token 和带密码的地址。">
        <Fields>
          <Tabs items={[...KINDS]} value={cloudSync.syncKind()} onChange={(k) => cloudSync.syncKind.set(k)} />
          <View class="flex-row items-center">
            <Input
              class={FIELD}
              accessibilityLabel="同步地址"
              placeholder={dav() ? "目录地址，如 https://dav.jianguoyun.com/dav/FluxPlay" : "私有 Gist 的 ID 或链接"}
              value={cloudSync.syncUrl()}
              onChange={(e) => cloudSync.syncUrl.set(e.value)}
            />
          </View>
          <View class="flex-row items-center gap-2">
            {dav() ? <Input class={FIELD} accessibilityLabel="WebDAV 用户名" placeholder="用户名" value={cloudSync.syncUser()} onChange={(e) => cloudSync.syncUser.set(e.value)} /> : null}
            <SecretField label="密码或 Token" placeholder={dav() ? "应用密码" : "GitHub Token（要有 gist 权限）"} value={cloudSync.syncSecret()} onChange={(v) => cloudSync.syncSecret.set(v)} />
            <TextButton label="保存云同步" shown="保存" onPress={() => cloudSync.saveSyncConfig(cloudSync.syncKind(), cloudSync.syncUrl(), cloudSync.syncUser(), cloudSync.syncSecret())} />
          </View>
          <View class="flex-row items-center flex-wrap" style={{ gap: 8 }}>
            <TextButton kind="primary" label={cloudSync.syncBusy() ? "正在同步" : "上传到云端"} disabled={cloudSync.syncBusy()} onPress={() => void cloudSync.pushCloudSync()} />
            <TextButton label="从云端合并" disabled={cloudSync.syncBusy()} onPress={() => void cloudSync.pullCloudSync()} />
            {cloudSync.lastSyncAt() ? <Text class="text-[12px] text-muted-foreground">{`上次同步：${cloudSync.lastSyncAt()}`}</Text> : null}
          </View>
        </Fields>
      </Group>
      <Group title="追番列表同步" note="一集看过 85% 后，把集数记到你的 AniList 或 Simkl。填哪家就同步哪家；Simkl 要填在它那里登记的应用的 Client ID。">
        <Fields>
          <View class="flex-row items-center gap-2">
            <SecretField label="AniList Token" value={tracker.anilistToken()} onChange={(v) => tracker.anilistToken.set(v)} />
            <SecretField label="Simkl Token" value={tracker.simklToken()} onChange={(v) => tracker.simklToken.set(v)} />
            <SecretField label="Simkl Client ID" value={tracker.simklClient()} onChange={(v) => tracker.simklClient.set(v)} />
          </View>
          <View class="flex-row items-center" style={{ gap: 12 }}>
            <Toggle label="看完自动同步" on={tracker.trackerAutoSync()} onChange={(v) => tracker.trackerAutoSync.set(v)} />
            <Text class="text-[13px] text-foreground">看完自动同步</Text>
            <Text class="flex-1 text-[12px] text-muted-foreground line-clamp-1">{tracker.lastSyncNote() ? `最近：${tracker.lastSyncNote()}` : ""}</Text>
            <TextButton kind="primary" label="保存追番同步" shown="保存" onPress={() => tracker.saveTrackerConfig(tracker.anilistToken(), tracker.simklToken(), tracker.simklClient(), tracker.trackerAutoSync())} />
          </View>
        </Fields>
      </Group>
      <Group title="备份">
        <Row first title="导出备份" hint="历史、收藏、片单、生词和设置。不含账号登录。">
          <TextButton icon="download" label="导出备份" shown="导出" onPress={() => void backUp(secrets())} />
        </Row>
        <SwitchRow
          title="把密钥和密码也写进去"
          hint={secrets() ? "AI Key、各种 Token、PIN 码和带密码的地址会以明文写进文件。只在自己换电脑时用，用完删掉。" : "现在不写：导入后要重新填 AI Key、Token 和带密码的地址。"}
          on={secrets()}
          onChange={(on) => secrets.set(on)}
        />
        <Row title="导入备份" hint="补上缺少的记录，并换成备份里的设置。备份里没有的密钥保持现在的。">
          <TextButton label="导入备份" shown="导入" onPress={() => void takeBack()} />
        </Row>
      </Group>
    </>
  );
}
