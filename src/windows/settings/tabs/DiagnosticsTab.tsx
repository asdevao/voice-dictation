import {
  Activity,
  AlertCircle,
  Bell,
  CheckCircle2,
  Download,
  FileText,
  FolderOpen,
  RefreshCw,
  Trash2,
  XCircle,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  clearLogView,
  exportLogs,
  getConnectionDiagnostics,
  listLogs,
  openLogDir,
  openPath,
  previewMicrophoneSwitchNotification,
} from '../../../bridge';
import { Badge, Button, EmptyState, Select } from '../../../components';
import { useI18n } from '../../../i18n';
import type {
  ConnectionDiagnostics,
  LogEntry,
  LogLevel,
} from '../../../types/ipc';
import { formatSettingsError, getParentDirectory } from '../types';

export interface DiagnosticsTabProps {
  onReportError: (message: string) => void;
}

type LogFilter = 'all' | LogLevel;

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function formatLogTime(timestampMs: number): string {
  const date = new Date(timestampMs);
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  const ss = String(date.getSeconds()).padStart(2, '0');
  const ms = String(date.getMilliseconds()).padStart(3, '0');
  return `${hh}:${mm}:${ss}.${ms}`;
}

function logBadgeVariant(
  level: LogLevel,
): 'danger' | 'warning' | 'info' | 'default' {
  switch (level) {
    case 'error':
      return 'danger';
    case 'warn':
      return 'warning';
    case 'info':
      return 'info';
    default:
      return 'default';
  }
}

export function DiagnosticsTab({
  onReportError,
}: DiagnosticsTabProps) {
  const { t } = useI18n();
  const [diag, setDiag] = useState<ConnectionDiagnostics | null>(null);
  const [loadingDiag, setLoadingDiag] = useState(false);

  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [loadingLogs, setLoadingLogs] = useState(false);
  const [levelFilter, setLevelFilter] = useState<LogFilter>('all');
  const [exportedPath, setExportedPath] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);

  const [sendingNotification, setSendingNotification] = useState(false);
  const [notificationResult, setNotificationResult] = useState<{
    ok: boolean;
    detail?: string;
  } | null>(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const refreshDiagnostics = useCallback(async () => {
    setLoadingDiag(true);
    try {
      const next = await getConnectionDiagnostics();
      setDiag(next);
    } catch (err) {
      onReportError(formatSettingsError(err, t));
    } finally {
      setLoadingDiag(false);
    }
  }, [onReportError, t]);

  const refreshLogs = useCallback(async () => {
    setLoadingLogs(true);
    try {
      const entries = await listLogs({ limit: 200 });
      setLogs(entries);
    } catch (err) {
      onReportError(formatSettingsError(err, t));
    } finally {
      setLoadingLogs(false);
    }
  }, [onReportError, t]);

  useEffect(() => {
    let active = true;
    void (async () => {
      try {
        const [nextDiag, nextLogs] = await Promise.all([
          getConnectionDiagnostics(),
          listLogs({ limit: 200 }),
        ]);
        if (!active) return;
        setDiag(nextDiag);
        setLogs(nextLogs);
      } catch (err) {
        if (active) {
          onReportError(formatSettingsError(err, t));
        }
      }
    })();
    return () => {
      active = false;
    };
  }, [onReportError, t]);

  const filteredLogs = useMemo(() => {
    if (levelFilter === 'all') {
      return logs;
    }
    return logs.filter((entry) => entry.level === levelFilter);
  }, [levelFilter, logs]);

  const handleClearView = async () => {
    try {
      await clearLogView();
      setLogs([]);
    } catch (err) {
      onReportError(formatSettingsError(err, t));
    }
  };

  const handleExportLogs = async () => {
    setExporting(true);
    try {
      const res = await exportLogs();
      if (res.path) {
        setExportedPath(res.path);
      }
    } catch (err) {
      onReportError(formatSettingsError(err, t));
    } finally {
      setExporting(false);
    }
  };

  const handleOpenLogDir = async () => {
    try {
      await openLogDir();
    } catch (err) {
      onReportError(formatSettingsError(err, t));
    }
  };

  const handleOpenExportedFolder = async (filePath: string) => {
    try {
      await openPath({ path: getParentDirectory(filePath) });
    } catch (err) {
      onReportError(formatSettingsError(err, t));
    }
  };

  const handleSendTestNotification = async () => {
    if (sendingNotification) {
      return;
    }
    setSendingNotification(true);
    setNotificationResult(null);
    try {
      await previewMicrophoneSwitchNotification();
      if (!mountedRef.current) return;
      setNotificationResult({ ok: true });
    } catch (err) {
      if (!mountedRef.current) return;
      setNotificationResult({
        ok: false,
        detail: formatSettingsError(err, t),
      });
    } finally {
      if (mountedRef.current) {
        setSendingNotification(false);
      }
    }
  };

  return (
    <div className="settings-page" data-testid="settings-tab-diagnostics">
        <h1 className="settings-page__title">{t('settings.diagnostics.title')}</h1>

      <div className="settings-page__scroll">
        {/* Connection Health Card */}
        <section className="settings-section">
          <div className="settings-card settings-diag-card" data-testid="diagnostics-connection-card">
            <div className="settings-diag-card__header">
              <div className="settings-diag-card__title-group">
                <Activity size={16} aria-hidden="true" />
                <h3 className="settings-diag-card__title">
                  {t('settings.diagnostics.connection.title')}
                </h3>
              </div>
              <Button
                variant="secondary"
                size="sm"
                loading={loadingDiag}
                icon={<RefreshCw size={13} />}
                data-testid="diagnostics-refresh-btn"
                onClick={() => void refreshDiagnostics()}
              >
                {t('settings.diagnostics.connection.refresh')}
              </Button>
            </div>

            <div className="settings-metric-grid">
              <div className="settings-metric-box">
                <span className="settings-metric-box__label">
                  {t('settings.diagnostics.metric.lastConnectMs')}
                </span>
                <span className="settings-metric-box__value" data-testid="metric-last-connect">
                  {diag?.lastConnectMs !== null && diag?.lastConnectMs !== undefined
                    ? `${diag.lastConnectMs} ms`
                    : t('settings.diagnostics.metric.none')}
                </span>
              </div>

              <div className="settings-metric-box">
                <span className="settings-metric-box__label">
                  {t('settings.diagnostics.metric.firstInterimMs')}
                </span>
                <span className="settings-metric-box__value" data-testid="metric-first-interim">
                  {diag?.firstInterimMs !== null && diag?.firstInterimMs !== undefined
                    ? `${diag.firstInterimMs} ms`
                    : t('settings.diagnostics.metric.none')}
                </span>
              </div>

              <div className="settings-metric-box">
                <span className="settings-metric-box__label">
                  {t('settings.diagnostics.metric.reconnectCount')}
                </span>
                <span
                  className={`settings-metric-box__value${
                    (diag?.reconnectCount ?? 0) > 0 ? ' is-warning' : ''
                  }`}
                  data-testid="metric-reconnect-count"
                >
                  {diag ? diag.reconnectCount : t('settings.diagnostics.metric.none')}
                </span>
              </div>

              <div className="settings-metric-box">
                <span className="settings-metric-box__label">
                  {t('settings.diagnostics.metric.pendingAudioBytes')}
                </span>
                <span className="settings-metric-box__value" data-testid="metric-pending-bytes">
                  {diag
                    ? formatBytes(diag.pendingAudioBytes)
                    : t('settings.diagnostics.metric.none')}
                </span>
              </div>
            </div>

            <div className="settings-diag-card__status">
              {diag?.lastError ? (
                <div className="settings-inline-error" role="alert" data-testid="diag-last-error">
                  <AlertCircle size={14} aria-hidden="true" />
                  <span>
                    <strong>{t('settings.diagnostics.connection.lastErrorLabel')}: </strong>
                    {diag.lastError}
                  </span>
                </div>
              ) : (
                <div className="settings-diag-healthy" data-testid="diag-healthy-badge">
                  <CheckCircle2 size={14} aria-hidden="true" />
                  <span>{t('settings.diagnostics.connection.healthy')}</span>
                </div>
              )}
            </div>
          </div>
        </section>

        {/* Application Log Viewer Card */}
        <section className="settings-section">
          <div className="settings-card settings-logs-card" data-testid="diagnostics-logs-card">
            <div className="settings-logs-card__header">
              <div className="settings-logs-card__title-group">
                <h3 className="settings-diag-card__title">
                  {t('settings.diagnostics.logs.title')}
                </h3>
                <Badge size="sm" variant="default" data-testid="logs-count-badge">
                  {t('settings.diagnostics.logs.count', {
                    shown: filteredLogs.length,
                    total: logs.length,
                  })}
                </Badge>
              </div>
              <div className="settings-logs-toolbar">
                <Select
                  size="sm"
                  ariaLabel={t('settings.diagnostics.logs.filterLabel')}
                  value={levelFilter}
                  onChange={(val) => setLevelFilter(val as LogFilter)}
                  className="settings-logs-filter"
                  options={[
                    { value: 'all', label: t('settings.diagnostics.logs.level.all') },
                    { value: 'error', label: t('settings.diagnostics.logs.level.error') },
                    { value: 'warn', label: t('settings.diagnostics.logs.level.warn') },
                    { value: 'info', label: t('settings.diagnostics.logs.level.info') },
                    { value: 'debug', label: t('settings.diagnostics.logs.level.debug') },
                    { value: 'trace', label: t('settings.diagnostics.logs.level.trace') },
                  ]}
                />
                <Button
                  variant="secondary"
                  size="sm"
                  loading={loadingLogs}
                  icon={<RefreshCw size={13} />}
                  data-testid="logs-refresh-btn"
                  onClick={() => void refreshLogs()}
                >
                  {t('settings.diagnostics.logs.refresh')}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<Trash2 size={13} />}
                  data-testid="logs-clear-btn"
                  onClick={() => void handleClearView()}
                >
                  {t('settings.diagnostics.logs.clear')}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  loading={exporting}
                  icon={<Download size={13} />}
                  data-testid="logs-export-btn"
                  onClick={() => void handleExportLogs()}
                >
                  {t('settings.diagnostics.logs.export')}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<FolderOpen size={13} />}
                  data-testid="logs-open-dir-btn"
                  onClick={() => void handleOpenLogDir()}
                >
                  {t('settings.diagnostics.logs.openDir')}
                </Button>
              </div>
            </div>

            {exportedPath ? (
              <div className="settings-logs-exported" data-testid="logs-exported-banner">
                <code className="settings-logs-exported__path" title={exportedPath}>
                  {t('settings.diagnostics.logs.exported', { path: exportedPath })}
                </code>
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<FolderOpen size={13} />}
                  onClick={() => void handleOpenExportedFolder(exportedPath)}
                >
                  {t('settings.diagnostics.logs.openExportedFolder')}
                </Button>
              </div>
            ) : null}

            <div className="settings-logs-viewport" data-testid="logs-list">
              {filteredLogs.length === 0 ? (
                <EmptyState
                  compact
                  icon={<FileText size={28} />}
                  title={t('settings.diagnostics.logs.emptyTitle')}
                  description={t('settings.diagnostics.logs.emptyDescription')}
                />
              ) : (
                <div className="settings-logs-table" role="log" aria-live="off">
                  {filteredLogs.map((entry, idx) => (
                    <div
                      key={`${entry.time}-${idx}`}
                      className={`settings-log-row settings-log-row--${entry.level}`}
                      data-testid="log-entry-row"
                    >
                      <span className="settings-log-row__time">
                        {formatLogTime(entry.time)}
                      </span>
                      <span className="settings-log-row__level">
                        <Badge size="sm" variant={logBadgeVariant(entry.level)}>
                          {entry.level.toUpperCase()}
                        </Badge>
                      </span>
                      <span className="settings-log-row__target" title={entry.target}>
                        {entry.target}
                      </span>
                      <span className="settings-log-row__message">{entry.message}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        </section>

        {/* System Notification Card */}
        <section className="settings-section settings-section--spaced">
          <div
            className="settings-card settings-diag-card"
            data-testid="diagnostics-notification-card"
          >
            <div className="settings-diag-card__header">
              <div className="settings-diag-card__title-group">
                <Bell size={16} aria-hidden="true" />
                <h3 className="settings-diag-card__title">
                  {t('settings.diagnostics.notification.title')}
                </h3>
              </div>
            </div>

            <p className="settings-form-card__footnote">
              {t('settings.diagnostics.notification.description')}
            </p>

            <div className="settings-form-card__footer">
              <Button
                variant="secondary"
                size="sm"
                loading={sendingNotification}
                icon={<Bell size={14} />}
                data-testid="diagnostics-test-notification-btn"
                onClick={() => void handleSendTestNotification()}
              >
                {sendingNotification
                  ? t('settings.diagnostics.notification.sending')
                  : t('settings.diagnostics.notification.send')}
              </Button>

              {notificationResult ? (
                <div
                  className={`settings-test-result${notificationResult.ok ? ' is-ok' : ' is-error'}`}
                  data-testid="diagnostics-notification-result"
                  role={notificationResult.ok ? 'status' : 'alert'}
                >
                  <Badge
                    variant={notificationResult.ok ? 'success' : 'danger'}
                    size="sm"
                    icon={
                      notificationResult.ok ? (
                        <CheckCircle2 size={12} />
                      ) : (
                        <XCircle size={12} />
                      )
                    }
                  >
                    {notificationResult.ok
                      ? t('settings.diagnostics.notification.sent')
                      : t('settings.diagnostics.notification.failed')}
                  </Badge>
                  {!notificationResult.ok && notificationResult.detail ? (
                    <span className="settings-test-result__detail">
                      {notificationResult.detail}
                    </span>
                  ) : null}
                </div>
              ) : null}
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
