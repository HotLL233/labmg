-- LabFlow-style Outbox Notification Center for LabOS-WZ 2.1.0

CREATE TABLE IF NOT EXISTS notification_channels (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(120) NOT NULL,
    channel_type VARCHAR(40) NOT NULL DEFAULT 'dingtalk_robot',
    webhook_url TEXT NOT NULL DEFAULT '',
    secret TEXT NOT NULL DEFAULT '',
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS notification_rules (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(160) NOT NULL,
    event_type VARCHAR(64) NOT NULL,
    warehouse_scope VARCHAR(32) NOT NULL DEFAULT '',
    region_id BIGINT NOT NULL DEFAULT 0,
    channel_id BIGINT REFERENCES notification_channels(id) ON DELETE SET NULL,
    recipient_user_ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    dingtalk_mention_user_ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    dingtalk_follow_recipients BOOLEAN NOT NULL DEFAULT false,
    is_default BOOLEAN NOT NULL DEFAULT false,
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_notification_rules_event
    ON notification_rules (event_type, is_active);

CREATE TABLE IF NOT EXISTS notification_templates (
    event_key VARCHAR(64) PRIMARY KEY,
    name VARCHAR(120) NOT NULL,
    title VARCHAR(255) NOT NULL,
    footer TEXT NOT NULL DEFAULT '',
    field_config_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    is_active BOOLEAN NOT NULL DEFAULT true,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS notification_events (
    id BIGSERIAL PRIMARY KEY,
    event_type VARCHAR(64) NOT NULL,
    resource_type VARCHAR(64) NOT NULL,
    resource_id VARCHAR(128) NOT NULL,
    dedupe_key VARCHAR(192) NOT NULL UNIQUE,
    payload_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    status VARCHAR(24) NOT NULL DEFAULT 'pending',
    processing_token VARCHAR(64),
    processing_started_at TIMESTAMPTZ,
    processing_failures INT NOT NULL DEFAULT 0,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    status_reason TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_notification_events_status_next
    ON notification_events (status, next_attempt_at);

CREATE TABLE IF NOT EXISTS notification_deliveries (
    id BIGSERIAL PRIMARY KEY,
    event_id BIGINT NOT NULL REFERENCES notification_events(id) ON DELETE CASCADE,
    channel_id BIGINT NOT NULL REFERENCES notification_channels(id) ON DELETE CASCADE,
    status VARCHAR(24) NOT NULL DEFAULT 'pending',
    attempts INT NOT NULL DEFAULT 0,
    response_summary TEXT NOT NULL DEFAULT '',
    last_error TEXT NOT NULL DEFAULT '',
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (event_id, channel_id)
);

CREATE TABLE IF NOT EXISTS in_app_notifications (
    id BIGSERIAL PRIMARY KEY,
    event_id BIGINT NOT NULL REFERENCES notification_events(id) ON DELETE CASCADE,
    user_id BIGINT NOT NULL,
    title VARCHAR(255) NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    target_url VARCHAR(255) NOT NULL DEFAULT '',
    is_read BOOLEAN NOT NULL DEFAULT false,
    read_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (event_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_in_app_notifications_user_unread
    ON in_app_notifications (user_id, is_read, created_at DESC);

CREATE TABLE IF NOT EXISTS notification_dingtalk_mentions (
    user_id BIGINT PRIMARY KEY,
    mobile VARCHAR(32) NOT NULL DEFAULT '',
    dingtalk_user_id VARCHAR(64) NOT NULL DEFAULT '',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS notification_settings (
    id INT PRIMARY KEY DEFAULT 1,
    public_base_url TEXT NOT NULL DEFAULT '',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO notification_settings (id, public_base_url)
VALUES (1, '')
ON CONFLICT (id) DO NOTHING;

CREATE TABLE IF NOT EXISTS notification_retry_audit (
    id BIGSERIAL PRIMARY KEY,
    event_id BIGINT NOT NULL REFERENCES notification_events(id) ON DELETE CASCADE,
    operator_id BIGINT NOT NULL,
    operator_name VARCHAR(120) NOT NULL DEFAULT '',
    reason TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Seed default templates for LabOS-WZ business events
INSERT INTO notification_templates (event_key, name, title, footer, field_config_json) VALUES
('request_submitted', '物资申报提交', '【物资申报】{{单号}} 待审核（{{申报人}}）', '请登录 LabOS 物资管理系统处理申报单。',
 '[{"key":"no","label":"申报单号","visible":true,"bold":true,"sortOrder":1},{"key":"title","label":"申报主题","visible":true,"bold":false,"sortOrder":2},{"key":"creatorName","label":"申报人","visible":true,"bold":false,"sortOrder":3},{"key":"scope","label":"申报范围","visible":true,"bold":false,"sortOrder":4},{"key":"itemCount","label":"明细数","visible":true,"bold":false,"sortOrder":5}]'::jsonb),
('request_approved', '物资申报通过', '【申报通过】{{单号}} 已通过审核', '可进入「到货验收」办理后续入库。',
 '[{"key":"no","label":"申报单号","visible":true,"bold":true,"sortOrder":1},{"key":"title","label":"申报主题","visible":true,"bold":false,"sortOrder":2},{"key":"actorName","label":"审核人","visible":true,"bold":false,"sortOrder":3}]'::jsonb),
('request_rejected', '物资申报退回', '【申报退回】{{单号}} 已被退回修改', '请核对退回原因后重新送审。',
 '[{"key":"no","label":"申报单号","visible":true,"bold":true,"sortOrder":1},{"key":"title","label":"申报主题","visible":true,"bold":false,"sortOrder":2},{"key":"actorName","label":"审核人","visible":true,"bold":false,"sortOrder":3},{"key":"reason","label":"退回原因","visible":true,"bold":true,"sortOrder":4}]'::jsonb),
('arrival_received', '到货验收入库', '【到货验收】{{单号}} 已完成入库', '库存台账与入库标签已更新。',
 '[{"key":"no","label":"申报单号","visible":true,"bold":true,"sortOrder":1},{"key":"materialName","label":"物资名称","visible":true,"bold":false,"sortOrder":2},{"key":"qty","label":"合格入库量","visible":true,"bold":false,"sortOrder":3},{"key":"actorName","label":"验收人","visible":true,"bold":false,"sortOrder":4}]'::jsonb),
('issue_submitted', '物资领用申请', '【领用申请】{{物资名称}}（{{申请人}}）', '请仓库管理员及时核对发放。',
 '[{"key":"materialName","label":"物资名称","visible":true,"bold":true,"sortOrder":1},{"key":"qty","label":"申请数量","visible":true,"bold":false,"sortOrder":2},{"key":"creatorName","label":"申请人","visible":true,"bold":false,"sortOrder":3},{"key":"purpose","label":"用途","visible":true,"bold":false,"sortOrder":4}]'::jsonb),
('issue_processed', '物资领用办理结果', '【领用结果】{{物资名称}} {{状态}}', '请核对实物领用或归还记录。',
 '[{"key":"materialName","label":"物资名称","visible":true,"bold":true,"sortOrder":1},{"key":"qty","label":"数量","visible":true,"bold":false,"sortOrder":2},{"key":"statusLabel","label":"办理状态","visible":true,"bold":true,"sortOrder":3},{"key":"actorName","label":"办理人","visible":true,"bold":false,"sortOrder":4}]'::jsonb),
('watch_warning', '库存预警推送', '【库存预警】{{月份}} 待处置预警 {{总数}} 项', '请在「物资维护 -> 库存预警」中核对并延期或转申报。',
 '[{"key":"month","label":"预警月份","visible":true,"bold":true,"sortOrder":1},{"key":"total","label":"预警总数","visible":true,"bold":true,"sortOrder":2},{"key":"summary","label":"明细摘要","visible":true,"bold":false,"sortOrder":3}]'::jsonb)
ON CONFLICT (event_key) DO NOTHING;

-- Seed default fallback rules (one per event_type if table is empty)
INSERT INTO notification_rules (name, event_type, is_default, is_active)
SELECT v.name, v.event_type, true, true
FROM (VALUES
    ('默认规则：物资申报提交', 'request_submitted'),
    ('默认规则：物资申报通过', 'request_approved'),
    ('默认规则：物资申报退回', 'request_rejected'),
    ('默认规则：到货验收入库', 'arrival_received'),
    ('默认规则：物资领用申请', 'issue_submitted'),
    ('默认规则：物资领用结果', 'issue_processed'),
    ('默认规则：库存预警推送', 'watch_warning')
) AS v(name, event_type)
WHERE NOT EXISTS (SELECT 1 FROM notification_rules WHERE is_default = true AND event_type = v.event_type);
