import { Component, type ReactNode } from "react";

interface MessageBoundaryProps {
  children: ReactNode;
}

interface MessageBoundaryState {
  failed: boolean;
}

/**
 * Wraps one message so that a problem while drawing it (a damaged picture, an
 * unexpected value) shows a small notice for that message instead of
 * blanking the whole app.
 */
export default class MessageBoundary extends Component<MessageBoundaryProps, MessageBoundaryState> {
  state: MessageBoundaryState = { failed: false };

  static getDerivedStateFromError(): MessageBoundaryState {
    return { failed: true };
  }

  componentDidCatch(error: unknown): void {
    console.error("A message could not be drawn", error);
  }

  render() {
    if (this.state.failed) {
      return (
        <div className="message-broken" role="note">
          This message could not be shown.{" "}
          <button type="button" className="link-btn" onClick={() => this.setState({ failed: false })}>
            Try again
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
