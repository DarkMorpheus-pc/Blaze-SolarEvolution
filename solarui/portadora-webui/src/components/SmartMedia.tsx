import React, { useEffect, useState } from 'react';
import { Box, Cpu, Globe, Layers, Shield, Terminal } from 'lucide-react';
import type { AurPackageItem, HighResScreenshot } from '../types/portadora.ts';

interface SmartAppIconProps {
  pkg: Pick<
    AurPackageItem,
    'name' | 'displayName' | 'iconHighResUrl' | 'iconFallbackUrl' | 'accentHex' | 'category' | 'isCli'
  >;
  size?: 'sm' | 'md' | 'lg' | 'xl';
  className?: string;
}

const SIZE_MAP = {
  sm: 'w-11 h-11',
  md: 'w-14 h-14',
  lg: 'w-20 h-20',
  xl: 'w-24 h-24',
};

export const SmartAppIcon: React.FC<SmartAppIconProps> = ({
  pkg,
  size = 'md',
  className = '',
}) => {
  const [activeSrc, setActiveSrc] = useState<string | undefined>(
    pkg.iconHighResUrl || pkg.iconFallbackUrl
  );
  const [loaded, setLoaded] = useState(false);
  const [failedAll, setFailedAll] = useState(false);

  useEffect(() => {
    const initial = pkg.iconHighResUrl || pkg.iconFallbackUrl;
    setActiveSrc(initial);
    setLoaded(false);
    setFailedAll(!initial);
  }, [pkg.name, pkg.iconHighResUrl, pkg.iconFallbackUrl]);

  const handleError = () => {
    if (
      activeSrc &&
      activeSrc === pkg.iconHighResUrl &&
      pkg.iconFallbackUrl &&
      pkg.iconFallbackUrl !== pkg.iconHighResUrl
    ) {
      setActiveSrc(pkg.iconFallbackUrl);
      return;
    }
    setFailedAll(true);
  };

  const renderFallbackGlyph = () => {
    if (pkg.isCli || pkg.category === 'devtools') return <Terminal className="w-1/2 h-1/2" />;
    if (pkg.category === 'security') return <Shield className="w-1/2 h-1/2" />;
    if (pkg.category === 'system') return <Cpu className="w-1/2 h-1/2" />;
    if (pkg.category === 'gaming') return <Layers className="w-1/2 h-1/2" />;
    if (pkg.category === 'productivity') return <Globe className="w-1/2 h-1/2" />;
    return <Box className="w-1/2 h-1/2" />;
  };

  return (
    <div
      className={`${SIZE_MAP[size]} app-squircle relative shrink-0 overflow-hidden flex items-center justify-center bg-[#E5E2DA] dark:bg-[#232326] border border-black/8 dark:border-white/8 ${className}`}
    >
      {!failedAll && activeSrc ? (
        <>
          {!loaded && (
            <div className="absolute inset-0 bg-[#DAD6CC] dark:bg-[#2A2A2E] animate-pulse" />
          )}
          <img
            src={activeSrc}
            alt={`${pkg.displayName} uygulama ikonu`}
            referrerPolicy="no-referrer"
            loading="lazy"
            onLoad={() => setLoaded(true)}
            onError={handleError}
            className={`w-full h-full object-contain p-1.5 transition-opacity duration-200 ${
              loaded ? 'opacity-100' : 'opacity-0'
            }`}
          />
        </>
      ) : (
        <div
          className="w-full h-full flex flex-col items-center justify-center text-[#F5F5F7] font-semibold select-none"
          style={{ backgroundColor: pkg.accentHex || '#1C4E80' }}
          aria-hidden="true"
        >
          {renderFallbackGlyph()}
        </div>
      )}
    </div>
  );
};

interface SmartScreenshotProps {
  pkg: Pick<
    AurPackageItem,
    'name' | 'displayName' | 'version' | 'description' | 'accentHex' | 'isCli' | 'depends'
  >;
  screenshot?: HighResScreenshot;
  preferHighRes?: boolean;
  className?: string;
  imgClassName?: string;
}

export const SmartScreenshot: React.FC<SmartScreenshotProps> = ({
  pkg,
  screenshot,
  preferHighRes = false,
  className = '',
  imgClassName = '',
}) => {
  const primaryUrl = screenshot
    ? preferHighRes
      ? screenshot.highResUrl
      : screenshot.previewUrl || screenshot.highResUrl
    : undefined;

  const secondaryUrl = screenshot
    ? preferHighRes
      ? screenshot.previewUrl
      : screenshot.highResUrl
    : undefined;

  const [src, setSrc] = useState<string | undefined>(primaryUrl);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(!primaryUrl);

  useEffect(() => {
    setSrc(primaryUrl);
    setLoaded(false);
    setFailed(!primaryUrl);
  }, [primaryUrl]);

  const handleError = () => {
    if (src && secondaryUrl && src !== secondaryUrl) {
      setSrc(secondaryUrl);
      return;
    }
    setFailed(true);
  };

  if (!failed && src) {
    return (
      <div className={`relative overflow-hidden bg-[#1A1A1C] ${className}`}>
        {!loaded && (
          <div className="absolute inset-0 bg-[#DFDCD4] dark:bg-[#242427] animate-pulse" />
        )}
        <img
          src={src}
          alt={screenshot?.caption || `${pkg.displayName} yüksek çözünürlüklü ekran görüntüsü`}
          referrerPolicy="no-referrer"
          loading={preferHighRes ? 'eager' : 'lazy'}
          onLoad={() => setLoaded(true)}
          onError={handleError}
          className={`w-full h-full object-cover transition-all duration-200 ${
            loaded ? 'opacity-100' : 'opacity-0'
          } ${imgClassName}`}
        />
      </div>
    );
  }

  return (
    <div
      className={`relative overflow-hidden bg-[#19191B] text-[#D1D1D6] px-4 py-3.5 flex flex-col justify-between select-none ${className}`}
    >
      <div className="flex items-center justify-between gap-2 border-b border-white/8 pb-2 text-[11px] font-mono text-[#8E8E93]">
        <span className="truncate">portadora-cil — {pkg.name}</span>
        <span className="shrink-0">Fedora 45</span>
      </div>
      <div className="my-auto py-2 font-mono text-[11px] space-y-1 leading-snug overflow-hidden">
        <div className="text-[#64B5F6] truncate">
          $ portadora audit --strict {pkg.name}@{pkg.version}
        </div>
        <div className="text-[#D1D1D6] truncate">
          target: ~/.local/share/portadora/roots/{pkg.name}
        </div>
        <div className="text-[#8E8E93] truncate">
          deps: {(pkg.depends || ['glibc']).slice(0, 4).join(', ')} → dnf5 fc45
        </div>
        <div className="text-[#66BB6A] truncate">
          sandbox: bwrap --unshare-all --ro-bind /usr /usr
        </div>
      </div>
      <div className="flex items-center justify-between gap-2 text-[11px] text-[#8E8E93] border-t border-white/8 pt-2">
        <span className="truncate">{pkg.displayName}</span>
        <span className="font-mono shrink-0">CIL İzolasyonu</span>
      </div>
    </div>
  );
};
