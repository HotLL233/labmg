# 群晖内网 HTTPS（本地 CA 备用方式）

如果要求手机不装证书，使用 [域名 + Lucky 方案](DOMAIN-LAN-HTTPS.md)，不要叠加本配置。

适用于本目录的 RuoYi 版 `compose.yaml`。不把此配置混入旧 Node 项目。使用现有 Compose 项目名、原 `.env` 和原数据卷；不要重新生成密钥或执行 `down -v`。

1. 在原项目 `.env` 追加 `LABOS_HTTPS_HOST=172.28.10.200`（换成群晖实际局域网 IPv4，只填 IP）和 `LABOS_HTTPS_PORT=8543`。请使用空闲端口，范围 1024–65535；若原 `LABOS_BIND_ADDRESS` 把 HTTP 开在局域网，可在 HTTPS 验证通过后改为 `127.0.0.1`。
2. 在 YML 所在目录用 File Station 建立 `https/data`。该目录含私钥，限制共享权限，升级要保留，**不要把整目录发给手机**。
3. 在群晖上以原项目名应用两份配置，例如（把 `labos-wz` 换成现有项目名）：

   ```sh
   docker compose -p labos-wz -f compose.yaml -f compose.https.yaml up -d --build backend web
   ```

   仅放行办公局域网到群晖的 `8443/TCP`，不用开放公网。HTTPS 只能从配置的群晖局域网 IP 访问。公网域名和外部反向代理本阶段不配置。
4. Caddy 签发后，从 `https/data/caddy/pki/authorities/local/root.crt` 取**公开根证书**。每部手机安装并信任一次；iPhone 手动安装后，还需在「设置 → 通用 → 关于本机 → 证书信任设置」启用完全信任。不要发送任何 `.key` 文件。
5. 手机在办公 Wi-Fi 用 `https://群晖IP:8443` 打开 LabOS，确认无证书警告，再进入「扫码 → 开启摄像头」并授权。系统的手机标签地址也会取这个 HTTPS 入口。换 IP 会影响旧标签；备份并保留 CA 目录，重建容器不需要重新分发同一根证书。

如连不上先查群晖防火墙、办公 Wi-Fi 隔离和端口占用；出现证书警告则检查根证书信任、访问 IP 和端口。没有实体群晖及手机验收前，不能把本机代理验证当作现场部署通过。
