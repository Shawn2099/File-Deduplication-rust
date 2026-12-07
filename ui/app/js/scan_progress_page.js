
    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function openCancelDialog() {
      document.getElementById('cancel-dialog').classList.remove('hidden');
    }

    function closeCancelDialog() {
      document.getElementById('cancel-dialog').classList.add('hidden');
    }

    function openCloseScanDialog() {
      document.getElementById('close-scan-dialog').classList.remove('hidden');
    }

    function closeCloseScanDialog() {
      document.getElementById('close-scan-dialog').classList.add('hidden');
    }

    function updateScanProgress({ percent, stage, stageLabel, processed, total }) {
      const percentEl = document.getElementById('scan-percent');
      const barEl = document.getElementById('scan-bar');
      const trackEl = document.getElementById('scan-bar-track');
      const stageEl = document.getElementById('scan-stage');
      const filesCardEl = document.getElementById('stage-files-card');
      const filesLabelEl = document.getElementById('stage-files-label');
      const filesCountEl = document.getElementById('stage-files-count');

      if (typeof percent === 'number' && !Number.isNaN(percent)) {
        const clamped = Math.max(0, Math.min(100, Math.round(percent)));
        percentEl.textContent = `${clamped}%`;
        percentEl.classList.remove('hidden');
        barEl.classList.remove('progress-indeterminate');
        barEl.style.width = `${clamped}%`;
        trackEl.setAttribute('aria-valuenow', String(clamped));
      } else {
        percentEl.classList.add('hidden');
        barEl.classList.add('progress-indeterminate');
        trackEl.removeAttribute('aria-valuenow');
      }

      if (stage) {
        stageEl.textContent = stage;
      }

      if (typeof processed === 'number' && typeof total === 'number' && total > 0) {
        filesCardEl.classList.remove('hidden');
        if (stageLabel) filesLabelEl.textContent = stageLabel;
        filesCountEl.textContent = `${processed.toLocaleString()} of ${total.toLocaleString()} files`;
      } else {
        filesCardEl.classList.add('hidden');
      }
    }
  
    // cvMenuListener
    document.addEventListener('click', (e) => {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      if (menu && btn && !menu.classList.contains('hidden') && !menu.contains(e.target) && !btn.contains(e.target)) {
        menu.classList.add('hidden');
        btn.setAttribute('aria-expanded', 'false');
      }
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        closeCancelDialog();
        closeCloseScanDialog();
        const menu = document.getElementById('app-menu-dropdown');
        const btn = document.getElementById('app-menu-btn');
        if (menu && btn && !menu.classList.contains('hidden')) {
          menu.classList.add('hidden');
          btn.setAttribute('aria-expanded', 'false');
        }
      }
    });
  