/** The original desktop mark, at twice the size on the welcome screen. */
export function BrandMark({ large = false }: { large?: boolean }) {
  return <svg width={large ? 66 : 33} height={large ? 64 : 32} viewBox="0 0 34 34" aria-hidden="true">
    <rect x="3" y="6" width="18" height="24" rx="3" fill="#ed92cc" transform="rotate(-14 12 18)" />
    <rect x="11" y="4" width="19" height="26" rx="3" fill="#b6a2ff" stroke="#201932" strokeWidth="2" transform="rotate(9 21 17)" />
    <path d="M21 8Q21 16 28 17Q21 17 20 25Q20 17 13 16Q20 16 21 8" fill="#201932" />
  </svg>;
}
