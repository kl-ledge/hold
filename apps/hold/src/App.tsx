import { useRootTheme } from "./lib/theme";
import { TitleBar } from "./views/TitleBar";

/**
 * Root view of Hold's window: the title bar over the bench. The theme follows Windows'
 * (the Theme setting arrives with Paramètres, lot 6).
 * @returns The window's content.
 */
export function App() {
  useRootTheme(undefined);
  return (
    <div className="hold-window">
      <TitleBar path="" />
      <main className="hold-bench" />
    </div>
  );
}
