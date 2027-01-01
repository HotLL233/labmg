<!-- Google Workspace 风格登录左侧品牌说明栏 -->
<template>
  <div class="login-left-view">
    <div class="brand-header">
      <ArtLogo size="36" />
      <span class="brand-name">{{ AppConfig.systemInfo.name }}</span>
    </div>

    <div class="brand-body">
      <h2>实验室物资与设备<br />一站有序管理</h2>
      <p class="brand-desc">连接试剂台账、设备履历与日常协作，每步流转清晰可溯。</p>

      <ul class="brand-highlights">
        <li>
          <span class="highlight-icon"><ArtSvgIcon icon="ri:flask-line" /></span>
          <div>
            <strong>智能库位与效期预警</strong>
            <span>按理化性质与房间职能推荐存放位置，实时监控临期与低库存</span>
          </div>
        </li>
        <li>
          <span class="highlight-icon"><ArtSvgIcon icon="ri:qr-scan-2-line" /></span>
          <div>
            <strong>一件一码与扫码流转</strong>
            <span>手机与电脑即扫即办验收、领用、归还与实物盘点</span>
          </div>
        </li>
        <li>
          <span class="highlight-icon"><ArtSvgIcon icon="ri:shield-check-line" /></span>
          <div>
            <strong>全量增量备份与权限审计</strong>
            <span>精细角色分工、完整操作留痕，支持自动备份与网盘同步</span>
          </div>
        </li>
      </ul>
    </div>
  </div>
</template>

<script setup lang="ts">
  import AppConfig from '@/config'
  import ArtLogo from '@/components/core/base/art-logo/index.vue'
  import ArtSvgIcon from '@/components/core/base/art-svg-icon/index.vue'

  defineProps<{
    hideContent?: boolean
  }>()
</script>

<style lang="scss" scoped>
  .login-left-view {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 28px;
    padding: 38px 36px;
    background:
      radial-gradient(circle at 0% 0%, rgb(26 115 232 / 8%) 0%, transparent 55%),
      linear-gradient(160deg, #f8fafd 0%, #eef4fe 100%);
    border-right: 1px solid #e7ebf2;

    .brand-header {
      display: flex;
      align-items: center;
      gap: 10px;
    }

    .brand-name {
      font-size: 16px;
      font-weight: 600;
      color: #1f1f1f;
    }

    .brand-body {
      display: flex;
      flex-direction: column;
      gap: 14px;

      h2 {
        margin: 0;
        font-size: 26px;
        font-weight: 600;
        line-height: 1.32;
        color: #1f1f1f;
      }

      .brand-desc {
        margin: 0;
        font-size: 13.5px;
        line-height: 1.65;
        color: #5f6368;
        text-wrap: pretty;
      }
    }

    .brand-highlights {
      display: grid;
      gap: 14px;
      padding: 0;
      margin: 8px 0 0;
      list-style: none;

      li {
        display: flex;
        align-items: flex-start;
        gap: 12px;
      }

      .highlight-icon {
        display: inline-flex;
        flex: none;
        align-items: center;
        justify-content: center;
        width: 34px;
        height: 34px;
        font-size: 17px;
        color: #1a73e8;
        background: #ffffff;
        border: 1px solid #dce6f7;
        border-radius: 10px;
      }

      strong {
        display: block;
        font-size: 13.5px;
        font-weight: 600;
        line-height: 1.35;
        color: #1f1f1f;
      }

      span:not(.highlight-icon) {
        display: block;
        margin-top: 2px;
        font-size: 12px;
        line-height: 1.5;
        color: #5f6368;
      }
    }

    @media only screen and (width <= 860px) {
      display: none;
    }
  }
</style>
