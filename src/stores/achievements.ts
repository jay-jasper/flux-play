import { api, type GrowthReport } from "../bridge/engine";
import type { IconName } from "../ui/icons";
import { saved } from "./app";
import { history } from "./library";
import { playlists } from "./playlists";
import * as study from "./study";

export interface AchievementBadge {
  id: string;
  icon: IconName;
  title: string;
  desc: string;
  unlocked: boolean;
}

/** Computes 12 collectible achievement badges from the user's real local watching & learning history. */
export function computeAchievements(report: GrowthReport): AchievementBadge[] {
  const hist = history();
  const cards = study.cards();
  const log = study.studyLog();
  const lateNight = hist.some((h) => {
    const hr = new Date(h.updated_at_secs * 1000).getHours();
    return hr >= 1 && hr < 5;
  });
  const usedLan = !!saved("lan_web_port");
  const usedOffice = saved("office_used") === "1";
  const usedNotes = (saved("personal_danmaku_notes_v1") || "{}").length > 4;

  return [
    { id: "first-watch", icon: "film", title: "初入影院", desc: "留下第 1 条观影记录", unlocked: report.history_count >= 1 },
    { id: "binge-10h", icon: "star", title: "资深影迷", desc: "看过的进度合计超过 10 小时", unlocked: report.watch_hours >= 10 },
    { id: "night-owl", icon: "history", title: "深夜修仙党", desc: "凌晨 1:00–5:00 仍在追番看片", unlocked: lateNight },
    { id: "collector", icon: "heart-filled", title: "追番收藏家", desc: "收藏 5 部以上喜爱的作品", unlocked: report.favorites_count >= 5 },
    { id: "multi-plat", icon: "globe", title: "全平台探索者", desc: "在 3 个以上不同平台留下足迹", unlocked: report.top_platforms.length >= 3 },
    { id: "vocab-10", icon: "cap", title: "生肉啃食者", desc: "在看片中挖出 10 张生词卡", unlocked: cards.length >= 10 },
    { id: "vocab-100", icon: "book", title: "百词斩学者", desc: "累计积累 100 张生词卡片", unlocked: cards.length >= 100 },
    { id: "mastered", icon: "trophy", title: "记忆大师", desc: "彻底掌握 10 张以上生词卡", unlocked: report.mastered_cards >= 10 },
    { id: "streak-7", icon: "chart", title: "七日连胜", desc: "连续 7 天完成外语学习打卡", unlocked: log.streak >= 7 },
    { id: "playlist", icon: "list", title: "金牌策展人", desc: "创建至少 1 个自定义片单", unlocked: playlists().length >= 1 },
    { id: "lan-theater", icon: "phone", title: "影院包场主", desc: "开启局域网随身影院 / 一起看", unlocked: usedLan },
    { id: "stealth", icon: "eye-off", title: "摸鱼隐身大师", desc: "使用办公隐身模式或二刷笔记弹幕", unlocked: usedOffice || usedNotes },
  ];
}
