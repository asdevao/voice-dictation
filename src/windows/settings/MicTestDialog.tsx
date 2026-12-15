import { X } from 'lucide-react';
import { Dialog, MicTestPanel } from '../../components';
import { useI18n } from '../../i18n';

export interface MicTestDialogProps {
  open: boolean;
  deviceId: string | null;
  onClose: () => void;
}

/**
 * Microphone test dialog opened in place from the general page.
 *
 * The frame follows the visual spec (§6.9): a 368 px wide panel with a small
 * muted caption and a 28 px close button in the header; the recording panel
 * itself is the shared `MicTestPanel`.
 */
export function MicTestDialog({ open, deviceId, onClose }: MicTestDialogProps) {
  const { t } = useI18n();
  const title = t('settings.micTestDialog.title');

  return (
    <Dialog
      open={open}
      onClose={onClose}
      ariaLabel={title}
      hideCloseButton
      size="sm"
      className="settings-mic-test-dialog"
    >
      <div className="settings-mic-test-dialog__header">
        <h2 className="settings-mic-test-dialog__heading">{title}</h2>
        <button
          type="button"
          className="settings-mic-test-dialog__close"
          aria-label={t('settings.micTestDialog.close')}
          title={t('settings.micTestDialog.close')}
          data-testid="mic-test-close-btn"
          onClick={onClose}
        >
          <X size={16} aria-hidden="true" />
        </button>
      </div>
      <MicTestPanel deviceId={deviceId} data-testid="settings-mic-test-panel" />
    </Dialog>
  );
}
