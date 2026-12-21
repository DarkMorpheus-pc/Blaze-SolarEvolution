import React, { useEffect, useRef, useState } from 'react';
import { Check, ChevronDown } from 'lucide-react';

export interface DropdownOption<T extends string> {
  value: T;
  label: string;
  shortLabel?: string;
}

interface AppDropdownProps<T extends string> {
  id: string;
  ariaLabel: string;
  prefix: string;
  value: T;
  options: Array<DropdownOption<T>>;
  onChange: (next: T) => void;
  className?: string;
}

export function AppDropdown<T extends string>({
  id,
  ariaLabel,
  prefix,
  value,
  options,
  onChange,
  className = '',
}: AppDropdownProps<T>) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  const current = options.find((o) => o.value === value) || options[0];

  return (
    <div ref={rootRef} className={`relative shrink-0 ${className}`}>
      <button
        id={id}
        type="button"
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((prev) => !prev)}
        className="inline-flex items-center justify-between gap-2 px-3 py-1.5 rounded-lg text-xs font-medium bg-[#E6E3DB] dark:bg-[#202023] border border-[#D4D0C7] dark:border-[#323236] text-[#1D1D1F] dark:text-[#EBEBF0] hover:bg-[#DDD9CE] dark:hover:bg-[#2A2A2E] transition-colors whitespace-nowrap focus:outline-none focus:ring-2 focus:ring-[#2997FF]/60"
      >
        <span className="flex items-center gap-1.5">
          <span className="text-[#6E6D68] dark:text-[#8E8E93]">{prefix}:</span>
          <span className="font-semibold">{current?.shortLabel || current?.label}</span>
        </span>
        <ChevronDown
          className={`w-3.5 h-3.5 text-[#6E6D68] dark:text-[#8E8E93] transition-transform duration-150 ${
            open ? 'rotate-180' : ''
          }`}
        />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label={ariaLabel}
          className="absolute right-0 mt-1.5 min-w-[215px] rounded-xl bg-[#FAF8F4] dark:bg-[#1E1E21] border border-[#D4D0C7] dark:border-[#34343A] shadow-xl py-1 z-50"
        >
          {options.map((opt) => {
            const active = opt.value === value;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={active}
                onClick={() => {
                  onChange(opt.value);
                  setOpen(false);
                }}
                className={`w-full px-3 py-2 text-left text-xs flex items-center justify-between gap-3 transition-colors ${
                  active
                    ? 'bg-[#E3E0D8] dark:bg-[#2C2C32] text-[#0066CC] dark:text-[#409CFF] font-semibold'
                    : 'text-[#2D2C29] dark:text-[#D8D8DE] hover:bg-[#ECE9E1] dark:hover:bg-[#26262B]'
                }`}
              >
                <span className="truncate">{opt.label}</span>
                {active && <Check className="w-3.5 h-3.5 shrink-0" />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
