import { useId } from "react";

/** Logo de MediaManager : un ticket de cinéma avec un play en creux. */
export function Logo({ size = 28 }: { size?: number }) {
  const id = useId().replace(/:/g, "");
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true" className="mm-logo">
      <defs>
        <linearGradient id={`g${id}`} gradientUnits="userSpaceOnUse" x1="6" y1="16" x2="58" y2="48"><stop offset="0" stopColor="#F43F5E" /><stop offset="1" stopColor="#BE123C" /></linearGradient>
        <mask id={`k${id}`} maskUnits="userSpaceOnUse" x="-10" y="-10" width="84" height="84">
          <rect x="-10" y="-10" width="84" height="84" fill="#fff" />
          <g fill="#000">
            <circle cx="22" cy="21" r="1.5" /><circle cx="22" cy="26.5" r="1.5" /><circle cx="22" cy="32" r="1.5" /><circle cx="22" cy="37.5" r="1.5" /><circle cx="22" cy="43" r="1.5" />
            <path d="M35 25 L46 32 L35 39 Z" stroke="#000" strokeWidth="2.5" strokeLinejoin="round" />
            <rect x="11" y="24" width="6" height="2.4" rx="1.2" /><rect x="11" y="29" width="6" height="2.4" rx="1.2" /><rect x="11" y="34" width="4" height="2.4" rx="1.2" />
          </g>
        </mask>
      </defs>
      <g transform="rotate(-10 32 32)">
        <path d="M10 16H54a4 4 0 0 1 4 4V27a5 5 0 0 0 0 10V44a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4V37a5 5 0 0 0 0-10V20a4 4 0 0 1 4-4Z" fill={`url(#g${id})`} mask={`url(#k${id})`} />
      </g>
    </svg>
  );
}
