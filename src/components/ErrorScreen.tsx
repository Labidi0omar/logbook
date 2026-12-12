import { Component, type ReactNode } from "react";
import { errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./ErrorScreen.module.css";

/** Without it, an error while drawing leaves an empty window. */
export class ErrorScreen extends Component<{ children: ReactNode }, { message: string | null }> {
  override state = { message: null };

  static getDerivedStateFromError(error: unknown) {
    return { message: errorMessage(error) };
  }

  override render() {
    const { message } = this.state;
    if (message === null) return this.props.children;
    return (
      <main className={styles.screen}>
        <h1>Logbook can’t show this page</h1>
        <p>Your data is safe, and tracking goes on. The error was: {message}</p>
        <Button kind="primary" autoFocus onClick={() => window.location.reload()}>
          Reload
        </Button>
      </main>
    );
  }
}
