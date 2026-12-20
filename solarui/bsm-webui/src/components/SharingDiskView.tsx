import React, { useState } from 'react';
import { ArrowRight, FolderSync, History, Plus } from 'lucide-react';
import { TranslationDictionary } from '../i18n/translations';
import { BtrfsSnapshot, WebDavMapping } from '../types/portadora';

interface SharingDiskViewProps {
  webdavEnabled: boolean;
  webdavHostBind: string;
  webdavGuestUrl: string;
  mappings: WebDavMapping[];
  snapshots: BtrfsSnapshot[];
  t: TranslationDictionary;
  onToggleWebdav: () => void;
  onToggleMapping: (mappingId: string) => void;
  onAddMapping: (
    guestPath: string,
    hostPath: string
  ) => Promise<{ ok: boolean; error?: string }> | { ok: boolean; error?: string };
  onCreateSnapshot: (
    label: string
  ) => Promise<{ ok: boolean; error?: string }> | { ok: boolean; error?: string };
  onRestoreSnapshot: (snapshotId: string) => void;
  onRequestDeleteSnapshot: (snapshot: BtrfsSnapshot) => void;
}

/**
 * Authentic macOS NSSwitch (toggles.md › Desktop (macOS) › Switches)
 * - Uses controlAccentColor (System Blue) when ON on macOS Sequoia/Tahoe
 * - Regular size (38x22px) for master settings
 * - Mini size (28x16px) for subordinate rows inside a grouped form
 */
const MacSwitch: React.FC<{
  checked: boolean;
  onChange: () => void;
  ariaLabel: string;
  size?: 'regular' | 'mini';
  disabled?: boolean;
}> = ({ checked, onChange, ariaLabel, size = 'regular', disabled = false }) => {
  const isMini = size === 'mini';
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={onChange}
      className={`relative inline-flex shrink-0 cursor-pointer items-center rounded-full p-[2px] transition-colors duration-150 disabled:cursor-not-allowed disabled:opacity-40 ${
        isMini ? 'h-[16px] w-[28px]' : 'h-[22px] w-[38px]'
      }`}
      style={{
        backgroundColor: checked ? 'var(--sys-blue)' : 'var(--switch-off)',
      }}
    >
      <span
        className={`rounded-full bg-white shadow-xs transition-transform duration-150 ${
          isMini ? 'h-[12px] w-[12px]' : 'h-[18px] w-[18px]'
        }`}
        style={{
          transform: checked
            ? isMini
              ? 'translateX(12px)'
              : 'translateX(16px)'
            : 'translateX(0px)',
        }}
      />
    </button>
  );
};

export const SharingDiskView: React.FC<SharingDiskViewProps> = ({
  webdavEnabled,
  webdavHostBind,
  webdavGuestUrl,
  mappings,
  snapshots,
  t,
  onToggleWebdav,
  onToggleMapping,
  onAddMapping,
  onCreateSnapshot,
  onRestoreSnapshot,
  onRequestDeleteSnapshot,
}) => {
  const [snapshotLabel, setSnapshotLabel] = useState('');
  const [snapshotError, setSnapshotError] = useState<string | null>(null);

  const [addingMapping, setAddingMapping] = useState(false);
  const [guestPathDraft, setGuestPathDraft] = useState('/Projects');
  const [hostPathDraft, setHostPathDraft] = useState(
    '/tmp/Projects'
  );
  const [mappingError, setMappingError] = useState<string | null>(null);

  const handleSnapshotSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const res = await onCreateSnapshot(snapshotLabel);
    if (!res.ok) {
      setSnapshotError(res.error || t.errors.snapEmpty);
      return;
    }
    setSnapshotLabel('');
    setSnapshotError(null);
  };

  const handleAddMappingSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const res = await onAddMapping(guestPathDraft, hostPathDraft);
    if (!res.ok) {
      setMappingError(res.error || t.errors.mappingSlash);
      return;
    }
    setMappingError(null);
    setAddingMapping(false);
    setGuestPathDraft('');
    setHostPathDraft('');
  };

  return (
    <div className="space-y-6">
      {/* 1. WebDAV File Sharing Grouped Form */}
      <section aria-labelledby="section-webdav">
        <div className="mb-1.5 flex items-baseline justify-between px-1">
          <h2
            id="section-webdav"
            className="text-[12px] font-semibold"
            style={{ color: 'var(--label)' }}
          >
            {t.sharing.webdavHeading}
          </h2>
          <span
            className="font-mono-tabular text-[11.5px]"
            style={{ color: 'var(--label-2)' }}
          >
            {webdavHostBind} → {webdavGuestUrl}
          </span>
        </div>

        <div className="macos-group-box overflow-hidden">
          {/* Primary Setting Row — Regular macOS Blue Switch */}
          <div className="macos-form-row flex items-center justify-between gap-4 px-3.5 py-2.5">
            <div className="min-w-0">
              <div
                className="flex items-center gap-2 text-[13px] font-medium"
                style={{ color: 'var(--label)' }}
              >
                <FolderSync
                  className="h-4 w-4 shrink-0"
                  style={{ color: 'var(--sys-blue)' }}
                  aria-hidden="true"
                />
                <span>{t.sharing.webdavTitle}</span>
              </div>
              <p className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {t.sharing.webdavSubtitle}
              </p>
            </div>

            <MacSwitch
              checked={webdavEnabled}
              onChange={onToggleWebdav}
              ariaLabel={t.sharing.webdavSwitchAria}
              size="regular"
            />
          </div>

          {/* Subordinate Directory Rows — Mini macOS Blue Switches (per toggles.md) */}
          {mappings.map((item) => (
            <div
              key={item.id}
              className="macos-form-row flex min-h-[36px] items-center justify-between gap-3 px-3.5 py-2"
              style={{ opacity: webdavEnabled ? 1 : 0.48 }}
            >
              <div className="font-mono-tabular flex min-w-0 flex-wrap items-center gap-2 text-[12px]">
                <span className="font-medium" style={{ color: 'var(--label)' }}>
                  {item.guestPath}
                </span>
                <ArrowRight
                  className="h-3 w-3 shrink-0"
                  style={{ color: 'var(--label-3)' }}
                  aria-hidden="true"
                />
                <span className="truncate" style={{ color: 'var(--label-2)' }}>
                  {item.hostPath}
                </span>
              </div>

              <MacSwitch
                checked={item.enabled}
                disabled={!webdavEnabled}
                onChange={() => onToggleMapping(item.id)}
                ariaLabel={t.sharing.mappingSwitchAria(item.guestPath)}
                size="mini"
              />
            </div>
          ))}

          {/* Inline Add Mapping Form */}
          {addingMapping && (
            <form
              onSubmit={handleAddMappingSubmit}
              className="macos-form-row space-y-2.5 px-3.5 py-3"
            >
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <div>
                  <label
                    htmlFor="guest-path-input"
                    className="mb-1 block text-[11.5px]"
                    style={{ color: 'var(--label-2)' }}
                  >
                    {t.sharing.guestPathLabel}
                  </label>
                  <input
                    id="guest-path-input"
                    type="text"
                    placeholder="/Projects"
                    value={guestPathDraft}
                    onChange={(e) => setGuestPathDraft(e.target.value)}
                    className="macos-text-field font-mono-tabular w-full text-xs"
                  />
                </div>
                <div>
                  <label
                    htmlFor="host-path-input"
                    className="mb-1 block text-[11.5px]"
                    style={{ color: 'var(--label-2)' }}
                  >
                    {t.sharing.hostPathLabel}
                  </label>
                  <input
                    id="host-path-input"
                    type="text"
                    placeholder="/tmp/Projects"
                    value={hostPathDraft}
                    onChange={(e) => setHostPathDraft(e.target.value)}
                    className="macos-text-field font-mono-tabular w-full text-xs"
                  />
                </div>
              </div>
              {mappingError && (
                <p
                  className="text-[11.5px]"
                  role="alert"
                  style={{ color: 'var(--sys-red)' }}
                >
                  {mappingError}
                </p>
              )}
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setAddingMapping(false)}
                  className="macos-push-btn"
                >
                  {t.sharing.cancelBtn}
                </button>
                <button type="submit" className="macos-push-btn-primary">
                  {t.sharing.addBtn}
                </button>
              </div>
            </form>
          )}

          {/* Authentic macOS Square '+' Action Bar Beneath Table (buttons.md › Square buttons) */}
          <div className="macos-form-row flex items-center justify-between px-2.5 py-1.5">
            <button
              type="button"
              onClick={() => {
                setMappingError(null);
                setAddingMapping((v) => !v);
              }}
              aria-label={t.sharing.addMappingAria}
              className="flex h-6 w-6 items-center justify-center rounded-[5px] transition-colors hover:bg-[var(--toolbar-hover)]"
              style={{ color: 'var(--label-2)' }}
            >
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
            <span
              className="font-mono-tabular text-[11px]"
              style={{ color: 'var(--label-2)' }}
            >
              {t.sharing.mountedCount(
                mappings.filter((m) => m.enabled).length
              )}
            </span>
          </div>
        </div>
      </section>

      {/* 2. Btrfs CoW Snapshot Grouped Box */}
      <section aria-labelledby="section-btrfs">
        <div className="mb-1.5 flex items-baseline justify-between px-1">
          <h2
            id="section-btrfs"
            className="text-[12px] font-semibold"
            style={{ color: 'var(--label)' }}
          >
            {t.sharing.btrfsHeading}
          </h2>
          <span
            className="font-mono-tabular text-[11.5px]"
            style={{ color: 'var(--label-2)' }}
          >
            {t.sharing.recordsCount(snapshots.length)}
          </span>
        </div>

        <div className="macos-group-box overflow-hidden">
          <form
            onSubmit={handleSnapshotSubmit}
            className="macos-form-row px-3.5 py-3"
          >
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <label htmlFor="btrfs-snapshot-label" className="sr-only">
                {t.sharing.snapshotInputAria}
              </label>
              <input
                id="btrfs-snapshot-label"
                type="text"
                placeholder={t.sharing.snapshotPlaceholder}
                value={snapshotLabel}
                onChange={(e) => {
                  setSnapshotLabel(e.target.value);
                  if (snapshotError) setSnapshotError(null);
                }}
                className="macos-text-field font-mono-tabular flex-1"
              />
              <button type="submit" className="macos-push-btn-primary">
                {t.sharing.takeSnapshotBtn}
              </button>
            </div>
            {snapshotError && (
              <p
                className="mt-1.5 text-[11.5px]"
                role="alert"
                style={{ color: 'var(--sys-red)' }}
              >
                {snapshotError}
              </p>
            )}
          </form>

          {snapshots.length === 0 ? (
            <div
              className="macos-form-row px-4 py-7 text-center text-[12px]"
              style={{ color: 'var(--label-2)' }}
            >
              {t.sharing.emptySnapshots}
            </div>
          ) : (
            snapshots.map((snap) => (
              <div
                key={snap.id}
                className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <History
                      className="h-3.5 w-3.5 shrink-0"
                      style={{ color: 'var(--label-2)' }}
                      aria-hidden="true"
                    />
                    <span
                      className="font-mono-tabular text-[13px] font-medium"
                      style={{ color: 'var(--label)' }}
                    >
                      {snap.label}
                    </span>
                  </div>
                  <div
                    className="font-mono-tabular mt-0.5 text-[11.5px]"
                    style={{ color: 'var(--label-2)' }}
                  >
                    {snap.subvolume} · {snap.createdAt} ·{' '}
                    {t.sharing.cowDiffLabel}: {snap.sizeMib} MiB
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  <button
                    type="button"
                    onClick={() => onRestoreSnapshot(snap.id)}
                    aria-label={t.sharing.restoreAria(snap.label)}
                    className="macos-push-btn"
                  >
                    {t.sharing.restoreBtn}
                  </button>
                  <button
                    type="button"
                    onClick={() => onRequestDeleteSnapshot(snap)}
                    aria-label={t.sharing.deleteAria(snap.label)}
                    className="macos-push-btn-destructive"
                  >
                    {t.sharing.deleteBtnEllipsis}
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      </section>
    </div>
  );
};
