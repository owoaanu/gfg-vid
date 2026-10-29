<script>
  import { blockingLoader } from '../lib/tasks.js';
</script>

{#if $blockingLoader.isActive}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="blocking-backdrop" on:click|stopPropagation>
    <div class="blocking-card">
      <div class="glow-orb"></div>
      
      <div class="spinner-container">
        <div class="outer-ring"></div>
        <div class="inner-core">⚡</div>
      </div>

      <div class="blocking-content">
        <h3 class="blocking-title">{$blockingLoader.title || 'Processing Editorial Pipeline...'}</h3>
        <p class="blocking-stage">{$blockingLoader.stage || 'Executing AI Analysis...'}</p>
        <span class="blocking-subtext">{$blockingLoader.subtext || 'User actions are temporarily locked to protect timeline integrity.'}</span>
      </div>

      <div class="blocking-footer">
        <span class="status-indicator">
          <span class="pulse-dot"></span> Pipeline Active • Please do not close app
        </span>
      </div>
    </div>
  </div>
{/if}

<style>
  .blocking-backdrop {
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 99999;
    background: rgba(4, 7, 14, 0.88);
    backdrop-filter: blur(12px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 1.5rem;
    user-select: none;
    cursor: wait;
    animation: fadeIn 0.25s ease forwards;
  }

  .blocking-card {
    position: relative;
    background: #0E1322;
    border: 1px solid rgba(99, 102, 241, 0.4);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.8), 0 0 30px rgba(99, 102, 241, 0.2);
    border-radius: var(--radius-lg);
    padding: 2.5rem 2rem;
    max-width: 480px;
    width: 100%;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1.25rem;
    overflow: hidden;
  }

  .glow-orb {
    position: absolute;
    top: -40px;
    left: 50%;
    transform: translateX(-50%);
    width: 160px;
    height: 160px;
    background: radial-gradient(circle, rgba(99, 102, 241, 0.25) 0%, transparent 70%);
    pointer-events: none;
  }

  .spinner-container {
    position: relative;
    width: 64px;
    height: 64px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .outer-ring {
    position: absolute;
    width: 100%;
    height: 100%;
    border: 3px solid rgba(255, 255, 255, 0.08);
    border-top-color: var(--accent-primary);
    border-right-color: var(--accent-cyan);
    border-radius: 50%;
    animation: spin 1s cubic-bezier(0.55, 0.25, 0.25, 0.9) infinite;
  }

  .inner-core {
    font-size: 1.6rem;
    animation: pulse 1.8s ease-in-out infinite alternate;
  }

  .blocking-content {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
  }

  .blocking-title {
    font-size: 1.15rem;
    font-weight: 700;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .blocking-stage {
    font-size: 0.9rem;
    font-weight: 600;
    color: #a5b4fc;
  }

  .blocking-subtext {
    font-size: 0.78rem;
    color: var(--text-muted);
    line-height: 1.4;
    max-width: 360px;
    margin: 0 auto;
  }

  .blocking-footer {
    padding-top: 0.5rem;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
    width: 100%;
  }

  .status-indicator {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.72rem;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .pulse-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #10b981;
    animation: blink 1.2s ease-in-out infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  @keyframes pulse {
    from { transform: scale(0.9); opacity: 0.8; }
    to { transform: scale(1.1); opacity: 1; }
  }

  @keyframes blink {
    0%, 100% { opacity: 1; transform: scale(1); }
    50% { opacity: 0.4; transform: scale(0.85); }
  }

  @keyframes fadeIn {
    from { opacity: 0; }
    to { opacity: 1; }
  }
</style>
