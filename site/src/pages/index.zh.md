---
title: 什么是 c2pa4cosplayer
---
c2pa4cosplayer 是一款面向 cosplay 摄影者与被摄者的 Windows、macOS、Linux 应用：只在自己的设备内为照片加上 C2PA 签名、隐形水印与识别编号，用随附文件向接收方说明许可范围，并在发现转载时保全证据、获得应对指引。由 NRSD（株式会社流山ソフトウェア開発）以 Apache-2.0 公开，不收取费用。

## 获取

官方获取渠道只有公开仓库 README 中列出的三个（GitHub Releases、README 中列出的 NRSD 香港镜像、Flathub）。其他网站分发的均非官方版本。各安装包的 SHA-256 与官方版的辨别方法（来源证明与发布证明；有签名的版本还有代码签名的签发方名称）见 README。

- [README（中文部分）](https://github.com/nrsd-ishikawasou/c2pa4cosplayer#中文)
- [Releases](https://github.com/nrsd-ishikawasou/c2pa4cosplayer/releases)

## 比对步骤（这张照片的签名者是谁）

1. 在[「核验」页](/zh/verify)打开图片。该页只在浏览器内读取图片，并从 C2PA 签名的证书链中显示签名者的昵称、声明所在账号与期望的声明码。应用内的「核验」也显示同样的内容。
2. 打开声明所在账号（URL），亲自查看其个人资料或置顶帖中是否有相同的声明码。
3. 有则是“该账号主人持有此签名密钥”的线索；没有则不构成线索。页面与应用都不判定一致与否。

## 本站内容

- [核验](/zh/verify)：在本地核验图片与随附文件
- [各国法律](/zh/rights/)：随附文件所指向的各国法律摘要与出处
- [条款与政策](/zh/terms/)：使用条款与隐私政策（含过去的版本）
- [无障碍](/zh/accessibility)：按 WCAG 2.2 成功标准逐条判定（OpenACR）
- [安全政策](/zh/security)：报告方式、组件漏洞通告（VEX）、Scorecard
- [故障与通知](/zh/notices)
- [扩展的隐私](/zh/extension-privacy)：浏览器扩展「保存证据」的隐私政策
- [Schema 与测试向量](/schema/)：记录的 JSON Schema，以及声明码、随附文件的测试向量（供专家在没有本系统时验证）
- [ODRL 扩展词汇](/ns/odrl/)：随附文件 `00_RIGHTS.json` 中 `nrsd:` 词汇的定义

## 立场

- 本系统不涉及 cosplay 原作（二次创作来源）的权利。
- 指引不构成法律意见。NRSD 不是法律专业人士，不对判断作出保证。
- NRSD 不收集用户信息。所有记录都保存在用户的设备中。NRSD 收到的只有用户自己发送的反馈邮件。
