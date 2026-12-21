import { localPath } from '../shared/path';

// The login illustration reuses the same mascot as the navigation and favicon.
export function Illustration() {
  return (
    <svg viewBox="0 0 400 360" aria-hidden="true" width="100%" fill="none"
      stroke="#493129" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round">
      <circle cx="200" cy="175" r="144" fill="#ffdda5" stroke="none" />
      <circle cx="200" cy="175" r="156" stroke="#efc389" strokeDasharray="3 8" strokeWidth="1.5" />
      <ellipse cx="200" cy="311" rx="148" ry="14" fill="#bf7934" opacity=".18" stroke="none" />
      <g fill="#fff9e6" stroke="#985222" strokeWidth="2">
        <path d="M64 75Q66 89 78 90Q66 93 64 105Q61 93 49 90Q61 89 64 75Z" />
        <path d="M323 146Q326 158 338 161Q326 163 323 175Q320 163 308 161Q320 158 323 146Z" />
      </g>
      <path d="M304 77l10-11m-1 26 13-4m-38-21 4-13" stroke="#cc7136" strokeWidth="5" />
      <path d="M87 262H61Q28 262 28 235T49 204T69 185V165" strokeWidth="8" />
      <path d="M87 262H61Q28 262 28 235T49 204T69 185V165" strokeWidth="2" stroke="#aa7666" />
      <path d="M60 162v-19h18v19" fill="#fff7e3" />
      <path d="M65 144v6m8-6v6" strokeWidth="2" />
      <rect x="56" y="154" width="26" height="20" rx="4" fill="#e87930" />
      <path d="M115 215Q116 139 200 139Q284 139 285 215" fill="#eaaa5e" />
      <path d="M149 219C150 175 251 173 252 219" fill="#ffe9bd" stroke="none" />
      <path d="M147 171Q200 196 253 171V184Q200 212 147 184Z" fill="#3b9c91" />
      <circle cx="200" cy="196" r="10" fill="#ffb64d" />
      <path d="M184 194Q183 183 198 182" stroke="white" opacity=".5" strokeWidth="2" />
      <image href={localPath('pug.svg')} x="80" y="2" width="240" height="204" transform="rotate(-6 200 105)" />
      <g>
        <rect x="102" y="291" width="32" height="19" rx="6" fill="#674e41" />
        <rect x="266" y="291" width="32" height="19" rx="6" fill="#674e41" />
        {[209, 256].map((y, index) => (
          <g key={y} transform={`translate(81 ${y})`}>
            <rect y="2" width="238" height="47" rx="11" fill="#cba385" />
            <rect width="238" height="41" rx="10" fill="#fff9ed" />
            <rect x="16" y="13" width="43" height="15" rx="7.5" fill="#4f3931" />
            <circle cx="27" cy="20.5" r="3.5" fill="#67eac0" stroke="none" />
            <circle cx="38" cy="20.5" r="3.5" fill={index ? '#9b7864' : '#67eac0'} stroke="none" />
            <circle cx="49" cy="20.5" r="3.5" fill="#ffb451" stroke="none" />
            <path d="M155 15v11m11-11v11m11-11v11m11-11v11m11-11v11m11-11v11m11-11v11" strokeWidth="4" stroke="#8e6652" />
          </g>
        ))}
        {[111, 239].map(x => (
          <g key={x} transform={`translate(${x} 193)`}>
            <path d="M0 20Q1 1 25 1Q49 1 50 20Q52 37 35 32Q25 37 15 32Q-2 37 0 20Z" fill="#ffd697" />
            <path d="M15 32Q13 29 16 23M35 32Q37 29 34 23" />
          </g>
        ))}
      </g>
    </svg>
  );
}
