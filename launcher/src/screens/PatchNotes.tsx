import { Cpu, Database, Gauge, Info, MemoryStick } from "lucide-react";
import { motion } from "motion/react";

const entries = [
  {
    version: "8GB OPTIMIZED · 0.1",
    date: "1 décembre 2026",
    title: "Optimisations mémoire et textures",
    items: [
      { icon: Database, title: "Allocation des textures", detail: "Le pool privilégie maintenant les plages libres les mieux adaptées pour limiter la fragmentation." },
      { icon: MemoryStick, title: "Textures : priorité à la V2", detail: "Le réglage expérimental de rétention VRAM a été retiré après une baisse de qualité visuelle. La V2 reste la référence tant que le nouveau chargement n’a pas été validé en jeu." },
      { icon: Gauge, title: "Profil GPU", detail: "Le launcher choisit un niveau DLSS de départ selon la VRAM détectée : Performance sous 10 Go, Balanced sous 20 Go, Quality au-delà." },
      { icon: Cpu, title: "Validation du moteur", detail: "Les 33 correctifs du moteur sont appliqués et la compilation Release a réussi sur CI." },
    ],
  },
];

export function PatchNotes() {
  return (
    <div className="page patch-notes-page">
      <motion.header className="patch-notes-header" initial={{ opacity: 0, y: 12 }} animate={{ opacity: 1, y: 0 }}>
        <span className="eyebrow">LEILA · CHANGELOG</span>
        <h1>Notes de mise à jour</h1>
        <p>Les changements réellement intégrés à cette branche.</p>
      </motion.header>
      {entries.map((entry) => (
        <motion.article key={entry.version} className="patch-notes-card" initial={{ opacity: 0, y: 12 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.08 }}>
          <div className="patch-notes-meta"><span>{entry.version}</span><time>{entry.date}</time></div>
          <h2>{entry.title}</h2>
          <ul>
            {entry.items.map(({ icon: Icon, title, detail }) => (
              <li key={title}>
                <span className="patch-notes-icon"><Icon size={17} /></span>
                <div><h3>{title}</h3><p>{detail}</p></div>
              </li>
            ))}
          </ul>
        </motion.article>
      ))}
      <aside className="patch-notes-disclaimer"><Info size={16} /><p>Compilation validée ne veut pas dire performances garanties en jeu. Les textures manquantes et la stabilité des FPS doivent encore être vérifiées sur la configuration cible.</p></aside>
    </div>
  );
}
