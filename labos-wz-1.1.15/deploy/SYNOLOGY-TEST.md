# LabOS 物资管理独立版群晖部署

将独立版源码复制到群晖独立目录，例如 `/volume1/docker/labos-wz`。从含 `compose.yaml` 的目录运行下列命令。首次构建在容器内使用 JDK、Maven 和 Node，从镜像源拉取构建与运行镜像。群晖需要已安装 Container Manager。

```sh
cd /volume1/docker/labos-wz
sh deploy/init-synology-env.sh
```

编辑生成的 `.env`，使用独立版的访问域名和未占用的 Web 端口。临时仅本机访问时可留空 `LABOS_PUBLIC_BASE_URL`。

```dotenv
LABOS_PUBLIC_BASE_URL=https://wz.example.com:8443
LABOS_HTTP_PORT=8188
LABOS_BIND_ADDRESS=127.0.0.1
```

```sh
docker compose config --quiet
docker compose up -d --build
docker compose ps
```

项目通过 `labos-wz` 名称管理 PostgreSQL 命名卷。首次启动时，PostgreSQL 初始化基础表，`migrate` 执行 066 和后续迁移。`migrate` 成功退出后，应用后端启动。用 `admin` 和 `.env` 中的 `LABOS_ADMIN_PASSWORD` 登录，在 **物资管理 → 公司存货档案** 导入 `reference/存货档案11_23.XLS`。

Lucky 与 LabOS 在同一 NAS 宿主机网络时，将独立版域名转发到 `http://127.0.0.1:8188` 并保留原始 Host。Lucky 若使用独立容器的桥接网络，可将两者接入同一受控代理网络并配置 Web 服务的容器地址。手机以可信 HTTPS 域名打开标签和扫码。管理员安装证书链，手机用户在浏览器首次使用时授权摄像头。[办公局域网 HTTPS](../docs/DOMAIN-LAN-HTTPS.md)

```sh
docker compose logs --tail=100 postgres migrate backend web
docker compose down
```

## 从 0.1.1 升级

在原项目目录运行 `docker compose down` 停机。更新源码、`sql/`、`deploy/` 和 Compose 文件，保留原 `.env`、项目名和命名卷。在相同项目名下执行 `docker compose up -d --build`，从 `docker compose logs migrate` 检查 066、067、068 的执行情况。升级完成后重新登录并核对固定角色。
