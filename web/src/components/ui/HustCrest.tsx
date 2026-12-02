interface HustCrestProps {
  className?: string;
  alt?: string;
}

export function HustCrest({
  className = 'hust-crest-frame',
  alt = 'Logo Đại học Bách khoa Hà Nội',
}: HustCrestProps) {
  return (
    <img
      src="/img/hust-crest.png"
      alt={alt}
      width={28}
      height={42}
      decoding="async"
      className={className}
    />
  );
}
