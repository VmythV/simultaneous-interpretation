// 实时总结面板的开关：展开时窗口不够宽就自动加宽，收起时还原
import { getCurrentWindow } from "@tauri-apps/api/window";
import { LogicalSize } from "@tauri-apps/api/dpi";
import { useSession } from "../../store/session";

const PANEL = 320;
let widened = false;
/** 本次会话里用户手动收起过 */
let userClosed = false;

export async function setPanelOpen(open: boolean, auto = false) {
  if (auto && userClosed) return;
  if (!open && !auto) userClosed = true;
  if (open && !auto) userClosed = false;
  useSession.setState({ panelOpen: open });
  try {
    const win = getCurrentWindow();
    const scale = await win.scaleFactor();
    const size = (await win.innerSize()).toLogical(scale);
    if (open && size.width < 760 + PANEL) {
      await win.setSize(new LogicalSize(size.width + PANEL, size.height));
      widened = true;
    } else if (!open && widened) {
      await win.setSize(new LogicalSize(Math.max(560, size.width - PANEL), size.height));
      widened = false;
    }
  } catch {
    // 改不了窗口大小也不影响使用
  }
}

/** 新的一次会话开始时重置"手动收起过" */
useSession.subscribe((s, prev) => {
  if (s.state === "starting" && prev.state === "idle") userClosed = false;
});
