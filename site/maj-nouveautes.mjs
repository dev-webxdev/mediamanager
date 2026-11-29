// Met à jour la page Nouveautés du site depuis src/changelog.ts (le même texte que dans l'appli).
//   node site/maj-nouveautes.mjs
import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";

const here = path.dirname(fileURLToPath(import.meta.url));
const src = fs.readFileSync(path.join(here, "..", "src", "changelog.ts"), "utf8");
const start = src.indexOf("[", src.indexOf("CHANGELOG"));
const end = src.lastIndexOf("];");
// le tableau est écrit en syntaxe JS simple (objets et chaînes) : on l'évalue tel quel
const list = Function(`return ${src.slice(start, end + 1)}`)();
const out = `// généré par maj-nouveautes.mjs — ne pas modifier à la main\nwindow.CHANGELOG = ${JSON.stringify(list, null, 1)};\n`;
fs.writeFileSync(path.join(here, "changelog.js"), out);
console.log(`${list.length} versions écrites dans site/changelog.js`);
// site Laravel (Laragon) : même fichier, s'il existe sur ce PC
const laravel = "C:/laragon/www/mediamanager/public";
if (fs.existsSync(laravel)) {
  fs.writeFileSync(path.join(laravel, "changelog.js"), out);
  console.log("… et dans le site Laravel");
}
