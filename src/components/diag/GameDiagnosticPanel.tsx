import React from "react";
import "./gameDiagnostics.css";

const symbols = {
  audio: <><path d="M4 13v-2a8 8 0 0 1 16 0v2" /><rect x="3" y="12" width="4" height="8" rx="2" /><rect x="17" y="12" width="4" height="8" rx="2" /></>,
  overlay: <><rect x="3" y="4" width="18" height="13" rx="2" /><path d="M8 21h8m-4-4v4M6 12h3l2-4 3 6 2-4h2" /></>,
  layers: <><path d="m3 8 9-5 9 5-9 5-9-5Zm0 4 9 5 9-5M3 16l9 5 9-5" /></>,
  crash: <><path d="M5 3h10l4 4v14H5zM14 3v5h5M7 14h3l2-4 2 7 2-3h1" /></>,
  rgb: <><circle cx="9" cy="10" r="5" /><circle cx="15" cy="10" r="5" /><circle cx="12" cy="15" r="5" /></>,
  defender: <><path d="m12 3 8 3v5c0 5-4 8-8 10-4-2-8-5-8-10V6l8-3Z" /><path d="m8.5 12 2.5 2.5 4.5-5" /></>,
};

type Props = {
  icon: keyof typeof symbols;
  title: string;
  description: string;
  action?: React.ReactNode;
  children?: React.ReactNode;
};

export function GameDiagnosticPanel({ icon, title, description, action, children }: Props) {
  const heading = React.useId();
  return <section className="card game-diag" aria-labelledby={heading}>
    <header className="gd-head">
      <span className="gd-icon" aria-hidden="true">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">{symbols[icon]}</svg>
      </span>
      <div className="gd-intro"><h2 id={heading}>{title}</h2><p>{description}</p></div>
      {action && <div className="gd-head-action">{action}</div>}
    </header>
    {children}
  </section>;
}
