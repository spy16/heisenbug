import type { ComponentChildren } from "preact";

/** The bit of markdown models use in chat. Builds elements, never HTML strings. */
export function Md({ text }: { text: string }) {
  return <div class="md">{blocks(text)}</div>;
}

function inline(text: string): ComponentChildren[] {
  return text.split(/(`[^`]+`|\*\*[^*]+\*\*|\*[^*\s][^*]*\*)/).map((part, i) => {
    if (i % 2 === 0) return part;
    if (part.startsWith("`")) return <code>{part.slice(1, -1)}</code>;
    if (part.startsWith("**")) return <strong>{inline(part.slice(2, -2))}</strong>;
    return <em>{part.slice(1, -1)}</em>;
  });
}

const cells = (row: string) => row.trim().replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map((c) => c.trim().replaceAll("\\|", "|"));
const isRule = (row: string | undefined) => !!row && /^\s*\|?[\s:|-]*-[\s:|-]*$/.test(row) && row.includes("|");

function blocks(text: string): ComponentChildren[] {
  const lines = text.replaceAll("\r", "").split("\n");
  const out: ComponentChildren[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
    } else if (line.trim().startsWith("```")) {
      const body: string[] = [];
      for (i++; i < lines.length && !lines[i].trim().startsWith("```"); i++) body.push(lines[i]);
      i++;
      out.push(<pre>{body.join("\n")}</pre>);
    } else if (line.includes("|") && isRule(lines[i + 1])) {
      const head = cells(line);
      const rows: string[][] = [];
      for (i += 2; i < lines.length && lines[i].includes("|"); i++) rows.push(cells(lines[i]));
      out.push(
        <div class="scroll">
          <table>
            <thead><tr>{head.map((c) => <th>{inline(c)}</th>)}</tr></thead>
            <tbody>{rows.map((r) => <tr>{r.map((c) => <td>{inline(c)}</td>)}</tr>)}</tbody>
          </table>
        </div>,
      );
    } else if (/^\s*([-*]|\d+[.)])\s+/.test(line)) {
      const ordered = /^\s*\d/.test(line);
      const items: string[] = [];
      for (; i < lines.length && /^\s*([-*]|\d+[.)])\s+/.test(lines[i]); i++) items.push(lines[i].replace(/^\s*([-*]|\d+[.)])\s+/, ""));
      const li = items.map((t) => <li>{inline(t)}</li>);
      out.push(ordered ? <ol>{li}</ol> : <ul>{li}</ul>);
    } else {
      const body: string[] = [];
      for (; i < lines.length && lines[i].trim() && !lines[i].trim().startsWith("```") && !(lines[i].includes("|") && isRule(lines[i + 1])) && (!body.length || !/^\s*([-*]|\d+[.)])\s+/.test(lines[i])); i++)
        body.push(lines[i].replace(/^#+\s+/, ""));
      out.push(<p>{inline(body.join(" "))}</p>);
    }
  }
  return out;
}
