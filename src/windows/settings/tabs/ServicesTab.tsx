import {
  CheckCircle2,
  Cloud,
  Info,
  PlugZap,
  RotateCcw,
  Save,
  Sparkles,
  XCircle,
} from 'lucide-react';
import { useMemo, useState } from 'react';
import { testAsrConnection, testLlmConnection } from '../../../bridge';
import { Badge, Button, Input, Switch } from '../../../components';
import { useI18n } from '../../../i18n';
import type { Settings, TestResult } from '../../../types/ipc';
import { formatSettingsError, type SettingsPatch } from '../types';

type AsrSettings = Settings['asr'];
type LlmSettings = Settings['llm'];

export interface ServicesTabProps {
  settings: Settings;
  onPatch: (patch: SettingsPatch, successMessage?: string) => Promise<boolean>;
  onReportError: (message: string) => void;
}

function isValidAsrUrl(url: string): boolean {
  const trimmed = url.trim();
  if (trimmed.length === 0) return true;
  return /^(wss?|https?):\/\/\S+$/i.test(trimmed);
}

function isValidHttpUrl(url: string): boolean {
  const trimmed = url.trim();
  if (trimmed.length === 0) return true;
  return /^https?:\/\/\S+$/i.test(trimmed);
}

export function ServicesTab({
  settings,
  onPatch,
  onReportError,
}: ServicesTabProps) {
  const { t } = useI18n();

  const [prevAsr, setPrevAsr] = useState<AsrSettings>(settings.asr);
  const [prevLlm, setPrevLlm] = useState<LlmSettings>(settings.llm);
  const [asrDraft, setAsrDraft] = useState<AsrSettings>(() => ({ ...settings.asr }));
  const [llmDraft, setLlmDraft] = useState<LlmSettings>(() => ({ ...settings.llm }));
  const [asrUrlError, setAsrUrlError] = useState<string | null>(null);
  const [llmUrlError, setLlmUrlError] = useState<string | null>(null);

  const [saving, setSaving] = useState(false);
  const [testingAsr, setTestingAsr] = useState(false);
  const [testingLlm, setTestingLlm] = useState(false);
  const [asrResult, setAsrResult] = useState<TestResult | null>(null);
  const [llmResult, setLlmResult] = useState<TestResult | null>(null);

  if (
    prevAsr.url !== settings.asr.url ||
    prevAsr.userId !== settings.asr.userId ||
    prevAsr.token !== settings.asr.token
  ) {
    setPrevAsr(settings.asr);
    setAsrDraft({ ...settings.asr });
    setAsrUrlError(null);
  }

  if (
    prevLlm.baseUrl !== settings.llm.baseUrl ||
    prevLlm.apiKey !== settings.llm.apiKey ||
    prevLlm.polishModel !== settings.llm.polishModel ||
    prevLlm.translateModel !== settings.llm.translateModel
  ) {
    setPrevLlm(settings.llm);
    setLlmDraft({ ...settings.llm });
    setLlmUrlError(null);
  }

  const asrDirty = useMemo(
    () =>
      asrDraft.url !== settings.asr.url ||
      asrDraft.userId !== settings.asr.userId ||
      asrDraft.token !== settings.asr.token,
    [asrDraft, settings.asr],
  );

  const llmDirty = useMemo(
    () =>
      llmDraft.baseUrl !== settings.llm.baseUrl ||
      llmDraft.apiKey !== settings.llm.apiKey ||
      llmDraft.polishModel !== settings.llm.polishModel ||
      llmDraft.translateModel !== settings.llm.translateModel,
    [llmDraft, settings.llm],
  );

  const isDirty = asrDirty || llmDirty;

  const validateAll = (): boolean => {
    let valid = true;
    if (!isValidAsrUrl(asrDraft.url)) {
      const msg = t('settings.error.asrUrlInvalid');
      setAsrUrlError(msg);
      onReportError(msg);
      valid = false;
    } else {
      setAsrUrlError(null);
    }

    if (!isValidHttpUrl(llmDraft.baseUrl)) {
      const msg = t('settings.error.llmUrlInvalid');
      setLlmUrlError(msg);
      if (valid) onReportError(msg);
      valid = false;
    } else {
      setLlmUrlError(null);
    }
    return valid;
  };

  const handleSave = async (): Promise<boolean> => {
    if (!validateAll()) {
      return false;
    }
    setSaving(true);
    try {
      const patch: SettingsPatch = {};
      if (asrDirty) {
        patch.asr = {
          url: asrDraft.url.trim(),
          userId: asrDraft.userId.trim(),
          token: asrDraft.token.trim(),
        };
      }
      if (llmDirty) {
        patch.llm = {
          baseUrl: llmDraft.baseUrl.trim(),
          apiKey: llmDraft.apiKey.trim(),
          polishModel: llmDraft.polishModel.trim(),
          translateModel: llmDraft.translateModel.trim(),
        };
      }
      if (Object.keys(patch).length === 0) {
        return true;
      }
      return await onPatch(patch);
    } finally {
      setSaving(false);
    }
  };

  const handleReset = () => {
    setAsrDraft({ ...settings.asr });
    setLlmDraft({ ...settings.llm });
    setAsrUrlError(null);
    setLlmUrlError(null);
  };

  const handleTestAsr = async () => {
    if (!isValidAsrUrl(asrDraft.url)) {
      const msg = t('settings.error.asrUrlInvalid');
      setAsrUrlError(msg);
      onReportError(msg);
      return;
    }
    setAsrUrlError(null);
    setTestingAsr(true);
    setAsrResult(null);
    try {
      if (asrDirty) {
        const saved = await onPatch({
          asr: {
            url: asrDraft.url.trim(),
            userId: asrDraft.userId.trim(),
            token: asrDraft.token.trim(),
          },
        });
        if (!saved) {
          return;
        }
      }
      const res = await testAsrConnection();
      setAsrResult(res);
    } catch (err) {
      setAsrResult({
        ok: false,
        code: 'error',
        message: formatSettingsError(err, t),
        elapsedMs: 0,
      });
    } finally {
      setTestingAsr(false);
    }
  };

  const handleTestLlm = async () => {
    if (!isValidHttpUrl(llmDraft.baseUrl)) {
      const msg = t('settings.error.llmUrlInvalid');
      setLlmUrlError(msg);
      onReportError(msg);
      return;
    }
    setLlmUrlError(null);
    setTestingLlm(true);
    setLlmResult(null);
    try {
      if (llmDirty) {
        const saved = await onPatch({
          llm: {
            baseUrl: llmDraft.baseUrl.trim(),
            apiKey: llmDraft.apiKey.trim(),
            polishModel: llmDraft.polishModel.trim(),
            translateModel: llmDraft.translateModel.trim(),
          },
        });
        if (!saved) {
          return;
        }
      }
      const res = await testLlmConnection();
      setLlmResult(res);
    } catch (err) {
      setLlmResult({
        ok: false,
        code: 'error',
        message: formatSettingsError(err, t),
        elapsedMs: 0,
      });
    } finally {
      setTestingLlm(false);
    }
  };

  const formatTestDetail = (result: TestResult): string => {
    if (result.code === 'llmNotConfigured') {
      return t('settings.services.testCode.llmNotConfigured');
    }
    if (result.code === 'asrNotConfigured') {
      return t('settings.services.testCode.asrNotConfigured');
    }
    return result.message;
  };

  return (
    <div className="settings-page" data-testid="settings-tab-services">
        <h1 className="settings-page__title">{t('settings.services.title')}</h1>

      <div className="settings-page__scroll">
        <div className="settings-info-banner">
          <Info size={15} className="settings-info-banner__icon" aria-hidden="true" />
          <span>{t('settings.services.envHint')}</span>
        </div>

        {/* ASR Service Card */}
        <section className="settings-section" data-testid="services-asr-section">
          <div className="settings-card settings-form-card">
            <div className="settings-form-card__header">
              <span className="settings-form-card__icon" aria-hidden="true">
                <Cloud size={17} />
              </span>
              <div>
                <h3 className="settings-form-card__title">
                  {t('settings.services.asr.title')}
                </h3>
                <p className="settings-form-card__desc">
                  {t('settings.services.asr.description')}
                </p>
              </div>
            </div>

            <div className="settings-form-grid">
              <div className="settings-field">
                <label htmlFor="asr-url-input" className="settings-field-label">
                  {t('settings.services.asr.url.label')}
                </label>
                <Input
                  id="asr-url-input"
                  fullWidth
                  size="sm"
                  type="url"
                  value={asrDraft.url}
                  error={Boolean(asrUrlError)}
                  placeholder={t('settings.services.asr.url.placeholder')}
                  onChange={(e) => {
                    setAsrDraft((prev) => ({ ...prev, url: e.target.value }));
                    setAsrUrlError(null);
                  }}
                />
                {asrUrlError ? (
                  <div className="settings-field-error" role="alert">
                    {asrUrlError}
                  </div>
                ) : null}
              </div>

              <div className="settings-field-row-2">
                <div className="settings-field">
                  <label htmlFor="asr-userid-input" className="settings-field-label">
                    {t('settings.services.asr.userId.label')}
                  </label>
                  <Input
                    id="asr-userid-input"
                    fullWidth
                    size="sm"
                    value={asrDraft.userId}
                    placeholder={t('settings.services.asr.userId.placeholder')}
                    onChange={(e) =>
                      setAsrDraft((prev) => ({ ...prev, userId: e.target.value }))
                    }
                  />
                </div>

                <div className="settings-field">
                  <label htmlFor="asr-token-input" className="settings-field-label">
                    {t('settings.services.asr.token.label')}
                  </label>
                  <Input
                    id="asr-token-input"
                    fullWidth
                    size="sm"
                    type="password"
                    passwordToggle
                    value={asrDraft.token}
                    placeholder={t('settings.services.asr.token.placeholder')}
                    onChange={(e) =>
                      setAsrDraft((prev) => ({ ...prev, token: e.target.value }))
                    }
                  />
                </div>
              </div>
            </div>

            <p className="settings-form-card__footnote">
              {t('settings.services.asr.notice')}
            </p>

            <div className="settings-form-card__footer">
              <Button
                variant="secondary"
                size="sm"
                loading={testingAsr}
                icon={<PlugZap size={14} />}
                data-testid="test-asr-btn"
                onClick={() => void handleTestAsr()}
              >
                {testingAsr
                  ? t('settings.services.testing')
                  : t('settings.services.asr.test')}
              </Button>

              {asrResult ? (
                <div
                  className={`settings-test-result${asrResult.ok ? ' is-ok' : ' is-error'}`}
                  data-testid="asr-test-result"
                  role="status"
                >
                  <Badge
                    variant={asrResult.ok ? 'success' : 'danger'}
                    size="sm"
                    icon={
                      asrResult.ok ? (
                        <CheckCircle2 size={12} />
                      ) : (
                        <XCircle size={12} />
                      )
                    }
                  >
                    {asrResult.ok
                      ? t('settings.services.testOk', { ms: asrResult.elapsedMs })
                      : t('settings.services.testFailed', { ms: asrResult.elapsedMs })}
                  </Badge>
                  {!asrResult.ok && formatTestDetail(asrResult) ? (
                    <span className="settings-test-result__detail">
                      {formatTestDetail(asrResult)}
                    </span>
                  ) : null}
                </div>
              ) : null}
            </div>
          </div>
        </section>

        {/* LLM Polish & Translation Card */}
        <section className="settings-section" data-testid="services-llm-section">
          <div className="settings-card settings-form-card">
            <div className="settings-form-card__header">
              <span className="settings-form-card__icon" aria-hidden="true">
                <Sparkles size={17} />
              </span>
              <div>
                <h3 className="settings-form-card__title">
                  {t('settings.services.llm.title')}
                </h3>
                <p className="settings-form-card__desc">
                  {t('settings.services.llm.description')}
                </p>
              </div>
            </div>

            <div className="settings-inline-toggle">
              <div>
                <div className="settings-row__label">
                  {t('settings.services.llm.polishEnabled.label')}
                </div>
                <div className="settings-row__desc">
                  {t('settings.services.llm.polishEnabled.description')}
                </div>
              </div>
              <Switch
                id="services-llm-polish-switch"
                ariaLabel={t('settings.services.llm.polishEnabled.label')}
                checked={settings.polishEnabled}
                onChange={(checked) => void onPatch({ polishEnabled: checked })}
              />
            </div>

            <div className="settings-form-grid">
              <div className="settings-field">
                <label htmlFor="llm-baseurl-input" className="settings-field-label">
                  {t('settings.services.llm.baseUrl.label')}
                </label>
                <Input
                  id="llm-baseurl-input"
                  fullWidth
                  size="sm"
                  type="url"
                  value={llmDraft.baseUrl}
                  error={Boolean(llmUrlError)}
                  placeholder={t('settings.services.llm.baseUrl.placeholder')}
                  onChange={(e) => {
                    setLlmDraft((prev) => ({ ...prev, baseUrl: e.target.value }));
                    setLlmUrlError(null);
                  }}
                />
                {llmUrlError ? (
                  <div className="settings-field-error" role="alert">
                    {llmUrlError}
                  </div>
                ) : null}
              </div>

              <div className="settings-field">
                <label htmlFor="llm-apikey-input" className="settings-field-label">
                  {t('settings.services.llm.apiKey.label')}
                </label>
                <Input
                  id="llm-apikey-input"
                  fullWidth
                  size="sm"
                  type="password"
                  passwordToggle
                  value={llmDraft.apiKey}
                  placeholder={t('settings.services.llm.apiKey.placeholder')}
                  onChange={(e) =>
                    setLlmDraft((prev) => ({ ...prev, apiKey: e.target.value }))
                  }
                />
              </div>

              <div className="settings-field-row-2">
                <div className="settings-field">
                  <label htmlFor="llm-polish-model-input" className="settings-field-label">
                    {t('settings.services.llm.polishModel.label')}
                  </label>
                  <Input
                    id="llm-polish-model-input"
                    fullWidth
                    size="sm"
                    value={llmDraft.polishModel}
                    placeholder={t('settings.services.llm.polishModel.placeholder')}
                    onChange={(e) =>
                      setLlmDraft((prev) => ({ ...prev, polishModel: e.target.value }))
                    }
                  />
                </div>

                <div className="settings-field">
                  <label
                    htmlFor="llm-translate-model-input"
                    className="settings-field-label"
                  >
                    {t('settings.services.llm.translateModel.label')}
                  </label>
                  <Input
                    id="llm-translate-model-input"
                    fullWidth
                    size="sm"
                    value={llmDraft.translateModel}
                    placeholder={t('settings.services.llm.translateModel.placeholder')}
                    onChange={(e) =>
                      setLlmDraft((prev) => ({ ...prev, translateModel: e.target.value }))
                    }
                  />
                </div>
              </div>
            </div>

            <div className="settings-form-card__footer">
              <Button
                variant="secondary"
                size="sm"
                loading={testingLlm}
                icon={<PlugZap size={14} />}
                data-testid="test-llm-btn"
                onClick={() => void handleTestLlm()}
              >
                {testingLlm
                  ? t('settings.services.testing')
                  : t('settings.services.llm.test')}
              </Button>

              {llmResult ? (
                <div
                  className={`settings-test-result${llmResult.ok ? ' is-ok' : ' is-error'}`}
                  data-testid="llm-test-result"
                  role="status"
                >
                  <Badge
                    variant={llmResult.ok ? 'success' : 'danger'}
                    size="sm"
                    icon={
                      llmResult.ok ? (
                        <CheckCircle2 size={12} />
                      ) : (
                        <XCircle size={12} />
                      )
                    }
                  >
                    {llmResult.ok
                      ? t('settings.services.testOk', { ms: llmResult.elapsedMs })
                      : t('settings.services.testFailed', { ms: llmResult.elapsedMs })}
                  </Badge>
                  {!llmResult.ok && formatTestDetail(llmResult) ? (
                    <span className="settings-test-result__detail">
                      {formatTestDetail(llmResult)}
                    </span>
                  ) : null}
                </div>
              ) : null}
            </div>
          </div>
        </section>

        {/* Save / Discard bar */}
        <div className="settings-save-bar">
          <div className="settings-save-bar__status">
            {isDirty ? (
              <Badge variant="warning" dot size="sm">
                {t('settings.services.unsaved')}
              </Badge>
            ) : null}
          </div>
          <div className="settings-save-bar__actions">
            <Button
              variant="ghost"
              size="sm"
              disabled={!isDirty || saving}
              icon={<RotateCcw size={13} />}
              data-testid="services-reset-btn"
              onClick={handleReset}
            >
              {t('settings.services.reset')}
            </Button>
            <Button
              variant="primary"
              size="sm"
              disabled={!isDirty}
              loading={saving}
              icon={<Save size={13} />}
              data-testid="services-save-btn"
              onClick={() => void handleSave()}
            >
              {t('settings.services.save')}
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
