import { useEffect, useState } from "react";
import { Activity } from "lucide-react";
import { api, LivePerformance } from "../lib/api";

const mb = (n: number | null) => n == null ? "—" : Math.round(n).toLocaleString() + " MB";
const ms = (n: number | null) => n == null ? "—" : n.toFixed(1) + " ms";

export function Performance() {
  const [data, setData] = useState<LivePerformance | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let alive = true;
    const refresh = () => api.performance().then(v => { if (alive) { setData(v); setError(""); } }).catch(e => { if (alive) setError(String(e)); });
    refresh();
    const id = window.setInterval(refresh, 1000);
    return () => { alive = false; window.clearInterval(id); };
  }, []);
  const live = Boolean(data?.available);
  const pct = data?.textureVramBudgetMb && data.textureVramUsedMb != null ? Math.min(100, data.textureVramUsedMb / data.textureVramBudgetMb * 100) : null;
  return <div className="page performance-page">
    <div className="page-heading"><div><span className="eyebrow">FOXHOUND / LIVE TELEMETRY</span><h1>Performance</h1><p>Mesures du jeu et de Windows, actualisées chaque seconde</p></div><button className="secondary-button" onClick={() => void api.openFolder("logs")}><Activity size={14}/> Ouvrir les logs</button></div>
    <div className="performance-status"><i className={"performance-dot " + (live ? "live" : "")}/>{live ? "En direct · log actualisé il y a " + (data?.logAgeSeconds ?? 0) + " s" : "En attente : lance le jeu et laisse cet onglet ouvert"}{error ? " · " + error : ""}</div>
    <div className="performance-grid">
      <div className="glass-card performance-card"><small>FPS</small><strong>{data?.fps == null ? "—" : data.fps.toFixed(1)}</strong><span>Dernière mesure moteur</span></div>
      <div className="glass-card performance-card"><small>Temps par image</small><strong>{ms(data?.frameMs ?? null)}</strong><span>Objectif 30 FPS : 33,3 ms</span></div>
      <div className="glass-card performance-card"><small>RAM système</small><strong>{mb(data?.ramUsedMb ?? null)}</strong><span>{mb(data?.ramAvailableMb ?? null)} libres / {mb(data?.ramTotalMb ?? null)}</span></div>
      <div className="glass-card performance-card"><small>VRAM texture</small><strong>{mb(data?.textureVramUsedMb ?? null)}</strong><span>{data?.textureVramBudgetMb == null ? "Attente budget DXGI" : mb(data.textureVramBudgetMb) + " budget · " + pct?.toFixed(0) + "%"}</span></div>
    </div>
    <div className="glass-card performance-section"><h3>Temps moteur · moyenne des 30 dernières mesures</h3><div className="performance-metrics">
      <div className="performance-metric"><span>Préparation CPU</span><b>{ms(data?.cpuMs ?? null)}</b></div>
      <div className="performance-metric"><span>Copies buffers</span><b>{ms(data?.copyMs ?? null)}</b></div>
      <div className="performance-metric"><span>Rafraîchissement textures</span><b>{ms(data?.textureMs ?? null)}</b></div>
      <div className="performance-metric"><span>GPU / attente GPU</span><b>{ms(data?.gpuMs ?? null)}</b></div>
      <div className="performance-metric"><span>Copy-back</span><b>{ms(data?.copybackMs ?? null)}</b></div>
      <div className="performance-metric"><span>Draw calls</span><b>{data?.draws?.toLocaleString() ?? "—"}</b></div>
    </div></div>
    <div className="glass-card performance-section"><h3>Streaming textures</h3><div className="performance-metrics">
      <div className="performance-metric"><span>Slots en file</span><b>{data?.textureQueueSlots?.toLocaleString() ?? "—"}</b></div>
      <div className="performance-metric"><span>À traiter</span><b>{data?.textureQueueDue?.toLocaleString() ?? "—"}</b></div>
      <div className="performance-metric"><span>En attente mémoire</span><b>{data?.textureQueueWaiting?.toLocaleString() ?? "—"}</b></div>
      <div className="performance-metric"><span>Ligne VRAM interne</span><b>{mb(data?.textureVramLineMb ?? null)}</b></div>
      <div className="performance-metric"><span>RAM libre</span><b>{mb(data?.ramAvailableMb ?? null)}</b></div>
      <div className="performance-metric"><span>Âge des mesures</span><b>{data?.logAgeSeconds == null ? "—" : data.logAgeSeconds + " s"}</b></div>
    </div><p className="performance-help" style={{marginTop:14}}>La file compte les slots de textures vus par Foxhound, pas tous les fichiers de textures du jeu. Un tiret signifie que le moteur n'a pas encore fourni cette mesure.</p></div>
    <p className="performance-path">{data?.logPath ? "Log : " + data.logPath : "Aucun log de jeu trouvé."}</p>
    <p className="performance-help">Laisse cet onglet ouvert pendant le jeu. FPS et temps moteur viennent de Foxhound ; RAM vient de Windows. La VRAM apparaît quand le moteur publie son relevé DXGI.</p>
  </div>;
}