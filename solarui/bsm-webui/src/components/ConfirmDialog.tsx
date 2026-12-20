import React, { useEffect } from 'react';
import { Cpu } from 'lucide-react';

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description: string;
  confirmLabel: string;
  cancelLabel?: string;
  destructive?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * Authentic macOS NSAlert Sheet (alerts.md › Desktop (macOS))
 * - Displays the app's squircle icon (avoids overusing caution triangle per alerts.md)
 * - 13pt bold message text + 11pt informative description
 * - Equal-width 6px-radius macOS Push Buttons (Cancel on left, Action on right)
 * - Responds to Escape (Cancel) and Return (Confirm if non-destructive)
 */
export const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
  open,
  title,
  description,
  confirmLabel,
  cancelLabel = 'Vazgeç',
  destructive = true,
  onConfirm,
  onCancel,
}) => {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onCancel();
      } else if (e.key === 'Enter' && !destructive) {
        onConfirm();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, destructive, onCancel, onConfirm]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="nsalert-title"
      aria-describedby="nsalert-desc"
      onClick={onCancel}
    >
      <div
        className="macos-group-box w-full max-w-[310px] p-5 text-center shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* macOS App Icon in Alert Header */}
        <div
          className="mx-auto mb-3.5 flex h-12 w-12 items-center justify-center rounded-[12px] text-white shadow-md"
          style={{
            background: 'linear-gradient(155deg, #1e8fff 0%, #5856d6 100%)',
            boxShadow: 'inset 0 1px 0 rgba(255,255,255,0.32), 0 3px 8px rgba(0,0,0,0.25)',
          }}
          aria-hidden="true"
        >
          <Cpu className="h-6 w-6" />
        </div>

        <h2
          id="nsalert-title"
          className="text-[13.5px] font-bold tracking-tight"
          style={{ color: 'var(--label)' }}
        >
          {title}
        </h2>
        <p
          id="nsalert-desc"
          className="mt-1.5 text-[11.5px] leading-relaxed"
          style={{ color: 'var(--label-2)' }}
        >
          {description}
        </p>

        {/* Equal-sized macOS Push Buttons (Cancel on Left, Action on Right) */}
        <div className="mt-5 grid grid-cols-2 gap-2">
          <button
            type="button"
            onClick={onCancel}
            className="macos-push-btn w-full"
          >
            {cancelLabel}
          </button>
          <button
            type="button"
            onClick={onConfirm}
            className={
              destructive
                ? 'macos-push-btn-destructive w-full'
                : 'macos-push-btn-primary w-full'
            }
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
};
