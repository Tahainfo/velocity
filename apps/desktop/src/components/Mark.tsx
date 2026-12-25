/** The logo without its tile; same lanes as tools/brand/make-icons.py. */
export function Mark({ className }: { className?: string }) {
  return (
    <svg viewBox="87 116 338 308" className={className} fill="currentColor" aria-hidden>
      <rect x="87" y="116" width="50" height="158" rx="11" />
      <rect x="159" y="166" width="50" height="190" rx="11" />
      <rect x="231" y="228" width="50" height="196" rx="11" />
      <rect x="303" y="166" width="50" height="190" rx="11" />
      <rect x="375" y="116" width="50" height="158" rx="11" />
    </svg>
  );
}
