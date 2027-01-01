# FluxPlay Mobile (iOS / Android 原生壳)

基于 Capacitor 7 封装的 iOS / Android 独立客户端壳，无浏览器地址栏沉浸体验，支持局域网直连（Cleartext LAN）与 Cloudflare / Tailscale 公网 HTTPS 安全隧道。

## 快速打包

```bash
cd mobile
npm install

# 打包 iOS (需要 macOS + Xcode)
npm run init:ios
npm run open:ios

# 打包 Android (需要 Android Studio)
npm run init:android
npm run open:android
```

## 推荐搭配
1. 在桌面端 FluxPlay 打开 **设置 → 网络 → 局域网 Web 访问**（建议设置 PIN 码，公网访问需要至少 6 位）。
2. 如需出门在外通过 5G 访问，在同一页面点击 **Cloudflare HTTPS 隧道** 或 **Tailscale 组网地址**。
3. 在手机端 App 粘贴地址并输入 PIN 码。Cloudflare 隧道的地址每次开启都会变，要重新粘贴；局域网和 Tailscale 的地址一般不变。电脑上的服务重新开启后，要再输入一次 PIN 码。
