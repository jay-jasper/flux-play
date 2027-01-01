import { Image, Text, View } from "nsh";
import { Button } from "nsh/base";
import { SIGN_INS, accountOf, checkAccount, signIn, signOut } from "../../stores/accounts";
import { PLATFORM_NAMES } from "../../stores/app";
import { beam } from "../../ui/glass";
import { Logo, Spinner, TextButton } from "../../ui/kit";
import { Group, Sure } from "./parts";

const STATES = { checking: "正在确认", valid: "已登录", expired: "已过期", unknown: "已登录" } as const;

function AccountRow(p: { platform: string; first?: boolean }) {
  const { platform } = p;
  const account = () => accountOf(platform);
  const expired = () => account()?.state === "expired";
  const line = () => {
    const a = account();
    if (!a) return `登录后有：${SIGN_INS[platform]!.gives}`;
    if (a.state === "expired") return "平台不再认可这次登录，重新登录后就能恢复。";
    if (a.state === "unknown") return `登录信息还在，暂时查不到资料：${a.why}`;
    return a.note || SIGN_INS[platform]!.gives;
  };
  return (
    <View class={`flex-row items-center ${p.first ? "" : "border-t border-border"}`} style={{ minHeight: 76, paddingVertical: 16, gap: 16 }}>
      <View style={{ width: 44, height: 44 }}>
        {account()?.avatar ? (
          <>
            <Image src={account()!.avatar} style={{ width: 44, height: 44, borderRadius: 22, objectFit: "cover" }} />
            <View class="bg-background items-center justify-center" style={{ position: "absolute", right: -6, bottom: -6, width: 24, height: 24, borderRadius: 12 }}><Logo platform={platform} size={16} /></View>
          </>
        ) : (
          <View class="bg-muted items-center justify-center" style={{ width: 44, height: 44, borderRadius: 22 }}><Logo platform={platform} size={26} /></View>
        )}
      </View>
      <View class="flex-1" style={{ gap: 4 }}>
        <View class="flex-row items-center" style={{ gap: 8 }}>
          <Text class="text-[14px] font-semibold text-foreground line-clamp-1" style={{ flexShrink: 1 }}>{account()?.name || PLATFORM_NAMES[platform]!}</Text>
          {account() ? <Text class={`text-[12px] ${expired() ? "text-destructive" : "text-primary"} font-semibold`} style={{ flexShrink: 0 }}>{STATES[account()!.state]}</Text> : null}
        </View>
        <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{line()}</Text>
      </View>
      <View class="flex-row items-center" style={{ gap: 8, flexShrink: 0 }}>
        {account()?.state === "checking" ? <Spinner /> : null}
        {account()?.state === "unknown" ? <TextButton label="再查一次" onPress={() => void checkAccount(platform)} /> : null}
        {account() ? <Sure label="退出登录" confirm="确认退出" onPress={() => void signOut(platform)} /> : null}
        {!account() || expired() ? <Login platform={platform} again={expired()} /> : null}
      </View>
    </View>
  );
}

function Login(p: { platform: string; again: boolean }) {
  return (
    <Button
      accessibilityLabel={`登录${PLATFORM_NAMES[p.platform]}`}
      onPress={() => void signIn(p.platform)}
      class="items-center justify-center rounded-full transition duration-150 hover:opacity-90 active:scale-95 focus-visible:ring-2 focus-visible:ring-ring"
      style={{ ...beam(), height: 32, paddingHorizontal: 16 }}
    >
      <Text class="text-[13px] font-medium text-primary-foreground">{p.again ? "重新登录" : "登录"}</Text>
    </Button>
  );
}

const WITHOUT: [string, string][] = [
  ["youtube", "Google 不允许在应用内的网页里登录，所以这里只看公开视频。"],
  ["renren", "还没有接入登录，只能看不登录就开放的剧集。"],
  ["ximalaya", "还没有接入登录，只能听免费的节目和试听。"],
];

export function Accounts() {
  return (
    <>
      <Group title="账号">{Object.keys(SIGN_INS).map((platform, i) => <AccountRow first={i === 0} platform={platform} />)}</Group>
      <Group title="不能登录的平台">
        {WITHOUT.map(([platform, why], i) => (
          <View class={`flex-row items-center ${i === 0 ? "" : "border-t border-border"}`} style={{ minHeight: 60, paddingVertical: 12, gap: 16 }}>
            <View style={{ width: 44, alignItems: "center" }}><Logo platform={platform} size={28} /></View>
            <View class="flex-1" style={{ gap: 4 }}>
              <Text class="text-[14px] text-foreground">{PLATFORM_NAMES[platform]!}</Text>
              <Text class="text-[12px] text-muted-foreground" style={{ lineHeight: 18 }}>{why}</Text>
            </View>
          </View>
        ))}
      </Group>
      <Text class="text-[12px] text-foreground opacity-75 text-center" style={{ lineHeight: 18 }}>
        密码只在平台自己的网页里输入。登录信息存在这台电脑上，只发给对应的平台，备份里也没有。
      </Text>
    </>
  );
}
