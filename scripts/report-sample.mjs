// 渲染报告 HTML（与应用里用的是同一份渲染代码）：
//   npm run report:sample                         用内置样例数据 → docs/report-sample.html
//   node scripts/report-sample.mjs --input target/report.json [--out target/report.html]
//                                                 渲染 tingyi-cli summarize 生成的报告
// 借 Vite 的 SSR 加载器直接运行 src/report 下的 TypeScript（支持 ?raw 导入）。
import { readFileSync, writeFileSync } from "node:fs";
import { createServer } from "vite";

const arg = (name) => {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : undefined;
};
const input = arg("--input");
const out = arg("--out") ?? (input ? input.replace(/\.json$/, "") + ".html" : "docs/report-sample.html");

const server = await createServer({ server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
try {
  const { renderReportHtml } = await server.ssrLoadModule("/src/report/render.ts");
  const data = input ? JSON.parse(readFileSync(input, "utf8")) : (await server.ssrLoadModule("/src/report/sample.ts")).sampleReport();
  const html = renderReportHtml(data);
  writeFileSync(out, html);
  console.log(`已生成 ${out}（${Math.round(Buffer.byteLength(html) / 1024)} KB）`);
} finally {
  await server.close();
}
