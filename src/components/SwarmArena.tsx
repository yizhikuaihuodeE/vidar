import React from "react";
import { Flame, Square, CheckCircle2, AlertTriangle, Zap } from "lucide-react";
import type { SwarmStreamEvent } from "../types/vidar";

interface SwarmArenaProps {
  lanes: SwarmStreamEvent[];
  elapsedSec: number;
  stopping: boolean;
  onStopAll: () => void;
}

export const SwarmArena: React.FC<SwarmArenaProps> = ({
  lanes,
  elapsedSec,
  stopping,
  onStopAll,
}) => {
  const runningCount = lanes.filter((l) => l.status === "running" || l.status === "queued").length;
  const doneCount = lanes.filter((l) => l.status === "done").length;

  return (
    <section className="swarm-arena" role="status" aria-live="polite" aria-label="蜂群并发执行面板">
      <div className="swarm-arena-scan" aria-hidden="true" />

      <div className="swarm-arena-head">
        <div className="row-gap">
          <span className="swarm-core-badge">
            <Flame size={14} />
            SWARM OVERDRIVE
          </span>
          <span className="swarm-headline">
            {runningCount > 0
              ? `${lanes.length} 路子代理全速并发冲锋中（已完成 ${doneCount}/${lanes.length}）`
              : `蜂群冲锋结束 · ${doneCount}/${lanes.length} 路已收队`}
          </span>
        </div>

        <div className="row-gap">
          <span className="swarm-timer mono-text">{elapsedSec}s</span>
          <button
            type="button"
            className="swarm-kill-btn"
            disabled={stopping}
            onClick={onStopAll}
          >
            <Square size={11} />
            {stopping ? "急停中…" : "全部急停"}
          </button>
        </div>
      </div>

      <div className="swarm-lane-grid">
        {lanes.map((lane) => {
          const isRunning = lane.status === "running";
          const isDone = lane.status === "done";
          const isError = lane.status === "error" || lane.status === "cancelled";

          return (
            <div
              key={lane.laneId}
              className={`swarm-lane-card ${isRunning ? "active" : ""} ${isDone ? "done" : ""} ${
                isError ? "error" : ""
              }`}
            >
              <div className="row-between">
                <span className="swarm-lane-title">
                  <Zap size={12} style={{ color: isDone ? "#6ee7b7" : "#fb923c" }} />
                  #{lane.laneId} {lane.laneTitle}
                </span>
                <span className="swarm-lane-provider mono-text">{lane.provider}</span>
              </div>

              <div className="swarm-energy-track" aria-hidden="true">
                <div
                  className={`swarm-energy-bar ${isRunning ? "racing" : ""} ${isDone ? "full" : ""}`}
                />
              </div>

              <div className="swarm-lane-log truncate" title={lane.line}>
                {lane.line || "等待引擎点燃…"}
              </div>

              <div className="row-between swarm-lane-foot">
                <span className="row-gap" style={{ gap: 4 }}>
                  {isDone ? (
                    <>
                      <CheckCircle2 size={12} style={{ color: "#6ee7b7" }} />
                      <span style={{ color: "#6ee7b7" }}>已交付</span>
                    </>
                  ) : isError ? (
                    <>
                      <AlertTriangle size={12} style={{ color: "#fca5a5" }} />
                      <span style={{ color: "#fca5a5" }}>
                        {lane.status === "cancelled" ? "已停止" : "异常"}
                      </span>
                    </>
                  ) : (
                    <>
                      <span className="swarm-live-dot" />
                      <span>{isRunning ? "狂飙输出中" : "准备就绪"}</span>
                    </>
                  )}
                </span>
                <span className="mono-text">
                  {lane.linesCount} 行 · {lane.durationSec.toFixed(1)}s
                </span>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
};
