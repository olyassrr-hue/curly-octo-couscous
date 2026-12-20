import { useState, type FormEvent } from "react";

import { errorText } from "../api";
import { ChatIcon, EyeIcon, EyeOffIcon, LockIcon } from "./Icons";

interface LoginScreenProps {
  defaultProjectUrl: string;
  defaultAnonKey: string;
  onLogin: (
    projectUrl: string,
    anonKey: string,
    displayName: string,
    password: string,
  ) => Promise<void>;
}

/// Name and password only. The project URL and the publishable key are already
/// filled in, and are shown only when the person opens "Supabase project".
export default function LoginScreen({
  defaultProjectUrl,
  defaultAnonKey,
  onLogin,
}: LoginScreenProps) {
  const [displayName, setDisplayName] = useState("");
  const [password, setPassword] = useState("");
  const [projectUrl, setProjectUrl] = useState(defaultProjectUrl);
  const [anonKey, setAnonKey] = useState(defaultAnonKey);
  const [showPassword, setShowPassword] = useState(false);
  const [showProject, setShowProject] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    setError(null);
    setBusy(true);
    try {
      await onLogin(
        projectUrl.trim(),
        anonKey.trim(),
        displayName.trim(),
        password.trim(),
      );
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
        <p className="login-tagline">Chat with your people. No server to run.</p>
        <ul className="login-points">
          <li>
            <span className="point-dot" />
            Rooms with a name, a topic and an invite code
          </li>
          <li>
            <span className="point-dot" />
            Pictures, voice notes and text messages
          </li>
          <li>
            <span className="point-dot" />
            One app for Windows, Linux, macOS and iPhone
          </li>
        </ul>
        <p className="login-footnote">Built on Supabase. Your project, your rooms.</p>
      </section>

      <section className="login-card-wrap">
        <form className="login-card" onSubmit={handleSubmit}>
          <div className="login-card-head">
            <h2>Start chatting</h2>
            <p>A new name makes a new account. No email.</p>
          </div>

          <label className="field">
            <span className="field-label">Your name</span>
            <input
              className="input"
              type="text"
              value={displayName}
              onChange={(event) => setDisplayName(event.target.value)}
              placeholder="Ada"
              autoComplete="nickname"
              maxLength={32}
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
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                placeholder="At least 6 characters"
                autoComplete="current-password"
                minLength={6}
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

          <button
            className="link-button"
            type="button"
            onClick={() => setShowProject((open) => !open)}
          >
            {showProject ? "Hide Supabase project" : "Supabase project"}
          </button>

          {showProject ? (
            <>
              <label className="field">
                <span className="field-label">Project URL</span>
                <input
                  className="input"
                  type="url"
                  value={projectUrl}
                  onChange={(event) => setProjectUrl(event.target.value)}
                  placeholder="https://abcd.supabase.co"
                  spellCheck={false}
                  disabled={busy}
                />
              </label>
              <label className="field">
                <span className="field-label">Publishable key</span>
                <input
                  className="input"
                  type="password"
                  value={anonKey}
                  onChange={(event) => setAnonKey(event.target.value)}
                  placeholder="sb_publishable_..."
                  spellCheck={false}
                  disabled={busy}
                />
              </label>
            </>
          ) : null}

          {error ? (
            <div className="form-error" role="alert">
              {error}
            </div>
          ) : null}

          <button
            className="btn btn-primary btn-block btn-large"
            type="submit"
            disabled={busy || displayName.trim().length < 2 || password.trim().length < 6}
          >
            {busy ? (
              <>
                <span className="spinner spinner-small" /> Signing in…
              </>
            ) : (
              "Start chatting"
            )}
          </button>

          <p className="login-privacy">
            <LockIcon size={14} />
            The same name and password get your account back on another computer.
          </p>
        </form>
      </section>
    </div>
  );
}
