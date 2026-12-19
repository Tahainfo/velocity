import { Area, AreaChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { StatSample } from "@/lib/schemas";
import { mbit } from "@/lib/format";

/** Live throughput area chart (Mbit/s). Data is real backend samples only. */
export function SpeedChart({ data, height = 180, dataKey = "speedBps" }: { data: StatSample[]; height?: number; dataKey?: "speedBps" }) {
  const rows = data.map((s) => ({ t: s.tMs, v: Number(mbit(s[dataKey])) }));
  return (
    <div style={{ height }} className="w-full">
      <ResponsiveContainer width="100%" height="100%">
        <AreaChart data={rows} margin={{ top: 8, right: 4, bottom: 0, left: -18 }}>
          <defs>
            <linearGradient id="speedFill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#6d7dff" stopOpacity={0.42} />
              <stop offset="100%" stopColor="#8b5cf6" stopOpacity={0} />
            </linearGradient>
            <linearGradient id="speedStroke" x1="0" y1="0" x2="1" y2="0">
              <stop offset="0%" stopColor="#4d8dff" />
              <stop offset="100%" stopColor="#a78bfa" />
            </linearGradient>
          </defs>
          <XAxis dataKey="t" hide />
          <YAxis tick={{ fill: "#5b6479", fontSize: 11 }} axisLine={false} tickLine={false} width={48} allowDecimals={false} />
          <Tooltip
            cursor={{ stroke: "#3a4357" }}
            contentStyle={{ background: "#07080b", border: "1px solid #2a3142", borderRadius: 8, fontSize: 12 }}
            labelFormatter={(t) => new Date(Number(t)).toLocaleTimeString()}
            formatter={(v) => [`${String(v)} Mbit/s`, "throughput"]}
          />
          <Area type="monotone" dataKey="v" stroke="url(#speedStroke)" strokeWidth={2} fill="url(#speedFill)" isAnimationActive={false} />
        </AreaChart>
      </ResponsiveContainer>
    </div>
  );
}
