import { platform } from "nsh";

/** How ffmpeg is installed on this system. */
export const getFfmpeg = () =>
  platform.os === "macos" ? "在终端运行 brew install ffmpeg" : platform.os === "windows" ? "在 PowerShell 里运行 winget install Gyan.FFmpeg" : "用系统的软件包管理器安装 ffmpeg";
