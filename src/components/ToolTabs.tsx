import React, { useLayoutEffect, useRef, useState } from "react";
import type { NavGroup, NavItem } from "../App";
import { TKey, useLang } from "../i18n";

const categories: { label: TKey; tools: string[] }[] = [
  { label: "tabRecommended", tools: ["autoopt"] },
  { label: "tabAll", tools: ["optimize", "powerplan"] },
  { label: "tabGaming", tools: ["gameboost"] },
  { label: "tabGraphics", tools: ["gputweaks", "nvcontrol"] },
  { label: "tabDiagnostics", tools: ["deepcheck", "latency"] },
  { label: "tabAdvanced", tools: ["perftweaks", "bootopt"] },
];

type Open = (id: string) => void;

export function ToolTabs({ section, tool, open, profiles }: {
  section: NavGroup; tool: string; open: Open; profiles?: NavItem;
}) {
  const { t } = useLang();
  if (section.items.length < 2) return null;
  if (section.id !== "optimize") {
    return <TabRow label={section.group} items={section.items} selected={tool} open={open} />;
  }

  // Group only the tools already permitted in the current mode.
  const groups = categories.flatMap(({ label, tools }) => {
    const children = section.items.filter(item => tools.includes(item.id));
    return children.length ? [{ ...children[0], label: t(label), children }] : [];
  });
  const active = groups.find(group => group.children.some(item => item.id === tool));
  if (!active) return null;
  return <>
    <TabRow label={section.group} items={groups} selected={active.id} open={open} />
    {active.children.length > 1 &&
      <TabRow secondary label={active.label} items={active.children} selected={tool} open={open} />}
    {tool === "gameboost" && profiles &&
      <button className="btn small ghost profile-link" onClick={() => open(profiles.id)}>{profiles.label} →</button>}
  </>;
}

function TabRow({ label, items, selected, open, secondary }: {
  label: string; items: NavItem[]; selected: string; open: Open; secondary?: boolean;
}) {
  const { t } = useLang();
  const row = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ left: false, right: false });
  const measure = () => {
    const el = row.current!;
    const overflows = el.scrollWidth > el.parentElement!.clientWidth + 1;
    const left = overflows && el.scrollLeft > 1;
    const right = overflows && el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
    setEdges(old => old.left === left && old.right === right ? old : { left, right });
  };
  useLayoutEffect(() => {
    const el = row.current!;
    const reveal = () => {
      const tab = el.querySelector<HTMLElement>('[aria-selected="true"]')!;
      const start = tab.offsetLeft;
      const end = start + tab.offsetWidth;
      if (start < el.scrollLeft) el.scrollLeft = start;
      else if (end > el.scrollLeft + el.clientWidth) el.scrollLeft = end - el.clientWidth;
      measure();
    };
    reveal();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(reveal);
    observer.observe(el);
    for (const child of Array.from(el.children)) observer.observe(child);
    return () => observer.disconnect();
  }, [selected, label, items.length]);

  const arrow = (left: boolean) => <button className="tab-arrow"
    aria-label={t(left ? "tabsLeft" : "tabsRight")} disabled={left ? !edges.left : !edges.right}
    onClick={() => row.current!.scrollBy({ left: (left ? -1 : 1) * row.current!.clientWidth * 0.8 })}>
    {left ? "‹" : "›"}
  </button>;
  const overflow = edges.left || edges.right;
  return <div className={secondary ? "tab-row secondary" : "tab-row"}>
    {overflow && arrow(true)}
    <div className="section-tabs" ref={row} role="tablist" aria-label={label} onScroll={measure}>
      {items.map((item, index) => <button key={item.id} role="tab" data-tool={item.id}
        aria-controls="tool-panel" aria-selected={item.id === selected} tabIndex={item.id === selected ? 0 : -1}
        className={item.id === selected ? "section-tab active" : "section-tab"}
        title={item.desc} onClick={() => open(item.id)}
        onKeyDown={event => {
          const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1
            : event.key === "ArrowRight" ? (index + 1) % items.length
            : event.key === "ArrowLeft" ? (index + items.length - 1) % items.length : null;
          if (next === null) return;
          event.preventDefault();
          const button = row.current!.children[next] as HTMLButtonElement;
          button.focus({ preventScroll: true });
          if (next !== index) button.click();
        }}>
        {!secondary && <span aria-hidden="true">{item.icon}</span>} {item.label}
      </button>)}
    </div>
    {overflow && arrow(false)}
  </div>;
}
