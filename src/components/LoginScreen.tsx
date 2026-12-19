import { useState, type FormEvent } from "react";

import { errorText } from "../api";
import { ChatIcon, EyeIcon, EyeOffIcon, LockIcon } from "./Icons";

interface LoginScreenProps {
  onLogin: (homeserver: string, username: string, password: string) => Promise<void>;
}

export default function LoginScreen({ onLogin }: LoginScreenProps) {
  const [homeserver, setHomeserver] = useState("https://matrix.org");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    setError(null);
    setBusy(true);
    try {
      await onLogin(homeserver.trim(), username.trim(), password);
    } catch (loginError) {
      setError(errorText(loginError));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="login-screen">
      <div className="login-aurora" aria-hidden="true" />
      <section className="login-hero">
        <div className="brand-mark">
          <ChatIcon size={34} />
        </div>
        <h1 className="login-brand">Relay</h1>
        <p className="login-tagline">
          Your Matrix rooms, in a fast chat app that feels like home.
        </p>
        <ul className="login-points">
          <li>
            <span className="point-dot" />
            Encrypted rooms and direct messages
          </li>
          <li>
            <span className="point-dot" />
            Replies, edits, files and live typing
          </li>
          <li>
            <span className="point-dot" />
            One app for Linux, Windows and iPhone
          </li>
        </ul>
        <p className="login-footnote">Built on Matrix. Your server, your account.</p>
      </section>

      <section className="login-card-wrap">
        <form className="login-card" onSubmit={handleSubmit}>
          <div className="login-card-head">
            <h2>Welcome back</h2>
            <p>Sign in with your Matrix account.</p>
          </div>

          <label className="field">
            <span className="field-label">Homeserver</span>
            <input
              className="input"
              type="url"
              inputMode="url"
              name="homeserver"
              value={homeserver}
              onChange={(event) => setHomeserver(event.target.value)}
              placeholder="https://matrix.org"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              required
              disabled={busy}
            />
          </label>

          <label className="field">
            <span className="field-label">Username</span>
            <input
              className="input"
              type="text"
              name="username"
              value={username}
              onChange={(event) => setUsername(event.target.value)}
              placeholder="alice"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              autoComplete="username"
              required
              disabled={busy}
            />
          </label>

          <label className="field">
            <span className="field-label">Password</span>
            <div className="input-with-button">
              <input
                className="input"
                type={showPassword ? "text" : "password"}
                name="password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                placeholder="Your password"
                autoComplete="current-password"
                required
                disabled={busy}
              />
              <button
                className="input-icon-button"
                type="button"
                onClick={() => setShowPassword((visible) => !visible)}
                aria-label={showPassword ? "Hide password" : "Show password"}
                title={showPassword ? "Hide password" : "Show password"}
                disabled={busy}
              >
                {showPassword ? <EyeOffIcon size={18} /> : <EyeIcon size={18} />}
              </button>
            </div>
          </label>

          {error ? (
            <div className="form-error" role="alert">
              {error}
            </div>
          ) : null}

          <button className="btn btn-primary btn-block btn-large" type="submit" disabled={busy}>
            {busy ? (
              <>
                <span className="spinner spinner-small" /> Signing in…
              </>
            ) : (
              "Sign in"
            )}
          </button>

          <p className="login-privacy">
            <LockIcon size={14} />
            Your password goes only to your homeserver. Relay keeps your session on this device.
          </p>
        </form>
      </section>
    </div>
  );
}
