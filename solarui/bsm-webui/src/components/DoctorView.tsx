import React, { useState } from 'react';
import { AlertTriangle, CheckCircle2, XCircle } from 'lucide-react';
import { TranslationDictionary } from '../i18n/translations';
import { DoctorCheckItem } from '../types/portadora';

interface DoctorViewProps {
  overallStatus: string;
  selinuxMode: string;
  checks: DoctorCheckItem[];
  t: TranslationDictionary;
  onRescan: () => void;
  onRemediate: (checkId: string) => void;
}

export const DoctorView: React.FC<DoctorViewProps> = ({
  overallStatus,
  selinuxMode,
  checks,
  t,
  onRescan,
  onRemediate,
}) => {
  const [filter, setFilter] = useState<'all' | 'warn'>('all');

  const passCount = checks.filter((c) => c.severity === 'pass').length;
  const warnCount = checks.filter((c) => c.severity !== 'pass').length;

  const visibleChecks =
    filter === 'warn' ? checks.filter((c) => c.severity !== 'pass') : checks;

  return (
    <div className="space-y-4">
      {/* Top Summary & Segmented Filter + Push Button */}
      <div className="flex flex-col justify-between gap-2.5 px-0.5 sm:flex-row sm:items-center">
        <div className="text-[12px]" style={{ color: 'var(--label-2)' }}>
          {t.doctor.overallPrefix}:{' '}
          <span className="font-semibold" style={{ color: 'var(--label)' }}>
            {overallStatus}
          </span>{' '}
          · SELinux:{' '}
          <span
            className="font-mono-tabular"
            style={{ color: 'var(--label)' }}
          >
            {selinuxMode}
          </span>{' '}
          ·{' '}
          <span className="font-mono-tabular">
            {passCount}/{checks.length}
          </span>{' '}
          {t.doctor.passedLabel}
          {warnCount > 0 ? t.doctor.warningsLabel(warnCount) : ''}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div
            role="group"
            aria-label={t.doctor.filterGroupAria}
            className="inline-flex items-center gap-0.5 rounded-[6px] p-[2px]"
            style={{ backgroundColor: 'var(--segment-track)' }}
          >
            <button
              type="button"
              onClick={() => setFilter('all')}
              aria-pressed={filter === 'all'}
              className="min-h-[23px] rounded-[5px] px-2.5 py-0.5 text-[12px] font-medium whitespace-nowrap"
              style={{
                backgroundColor:
                  filter === 'all' ? 'var(--segment-thumb)' : 'transparent',
                boxShadow:
                  filter === 'all' ? 'var(--segment-thumb-shadow)' : 'none',
                color: 'var(--label)',
              }}
            >
              {t.doctor.filterAll(checks.length)}
            </button>
            <button
              type="button"
              onClick={() => setFilter('warn')}
              aria-pressed={filter === 'warn'}
              className="min-h-[23px] rounded-[5px] px-2.5 py-0.5 text-[12px] font-medium whitespace-nowrap"
              style={{
                backgroundColor:
                  filter === 'warn' ? 'var(--segment-thumb)' : 'transparent',
                boxShadow:
                  filter === 'warn' ? 'var(--segment-thumb-shadow)' : 'none',
                color: 'var(--label)',
              }}
            >
              {t.doctor.filterWarn(warnCount)}
            </button>
          </div>

          <button type="button" onClick={onRescan} className="macos-push-btn">
            {t.doctor.rescanBtn}
          </button>
        </div>
      </div>

      {/* Grouped Diagnostic Rows */}
      <div className="macos-group-box overflow-hidden">
        {visibleChecks.length === 0 ? (
          <div className="px-6 py-10 text-center">
            <CheckCircle2
              className="mx-auto h-5 w-5"
              style={{ color: 'var(--sys-green)' }}
              aria-hidden="true"
            />
            <p
              className="mt-2 text-[13px] font-medium"
              style={{ color: 'var(--label)' }}
            >
              {t.doctor.noWarningsTitle}
            </p>
            <p className="mt-0.5 text-[11.5px]" style={{ color: 'var(--label-2)' }}>
              {t.doctor.noWarningsSubtitle}
            </p>
          </div>
        ) : (
          visibleChecks.map((item) => {
            const isPass = item.severity === 'pass';
            const isWarn = item.severity === 'warn';
            const localizedCheck = t.doctor.checks[item.id];
            const displayTitle = localizedCheck
              ? localizedCheck.title
              : item.title;
            const displayDetail = localizedCheck
              ? isPass
                ? localizedCheck.detailPass
                : localizedCheck.detailWarn || localizedCheck.detailPass
              : item.detail;

            return (
              <div
                key={item.id}
                className="macos-form-row flex flex-col justify-between gap-2.5 px-3.5 py-2.5 sm:flex-row sm:items-center"
              >
                <div className="flex min-w-0 flex-1 items-start gap-2.5">
                  <div className="mt-0.5 shrink-0">
                    {isPass ? (
                      <CheckCircle2
                        className="h-4 w-4"
                        style={{ color: 'var(--sys-green)' }}
                        aria-hidden="true"
                      />
                    ) : isWarn ? (
                      <AlertTriangle
                        className="h-4 w-4"
                        style={{ color: 'var(--sys-orange)' }}
                        aria-hidden="true"
                      />
                    ) : (
                      <XCircle
                        className="h-4 w-4"
                        style={{ color: 'var(--sys-red)' }}
                        aria-hidden="true"
                      />
                    )}
                  </div>

                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5">
                      <span
                        className="text-[13px] font-medium"
                        style={{ color: 'var(--label)' }}
                      >
                        {displayTitle}
                      </span>
                      <span
                        className="shrink-0 text-[11.5px] font-medium whitespace-nowrap"
                        style={{
                          color: isPass
                            ? 'var(--sys-green)'
                            : isWarn
                            ? 'var(--sys-orange)'
                            : 'var(--sys-red)',
                        }}
                      >
                        {isPass
                          ? t.doctor.severity.pass
                          : isWarn
                          ? t.doctor.severity.warn
                          : t.doctor.severity.fail}
                      </span>
                    </div>
                    <p
                      className="font-mono-tabular mt-0.5 text-[11.5px] leading-relaxed break-words"
                      style={{ color: 'var(--label-2)' }}
                    >
                      {displayDetail}
                    </p>
                  </div>
                </div>

                {!isPass && item.id === 'lru_gen' && (
                  <button
                    type="button"
                    onClick={() => onRemediate(item.id)}
                    className="macos-push-btn-primary self-start sm:self-center"
                  >
                    {t.doctor.remediateLruBtn}
                  </button>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
