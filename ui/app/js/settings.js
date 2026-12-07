
    let customExcludedFolders = [
      'C:\\Temp_Exports',
      'D:\\Working_Drafts\\Unfinished'
    ];
    const sampleFoldersToAdd = [
      'E:\\Archive_Staging',
      'D:\\Old_Downloads',
      'Z:\\Shared_Temp'
    ];
    let sampleIndex = 0;
    let pendingProtectedToggleId = null;

    function renderCustomFolders() {
      const list = document.getElementById('custom-folders-list');
      if (customExcludedFolders.length === 0) {
        list.innerHTML = `
          <div class="px-gutter-md py-4 font-body text-body-sm text-light-on-surface-variant">
            No custom folders excluded. Click "Add Folder" to skip a specific folder during scans.
          </div>
        `;
        return;
      }

      list.innerHTML = customExcludedFolders.map((folder, index) => `
        <div class="px-gutter-md py-2.5 flex items-center justify-between gap-gutter-md">
          <div class="flex items-center gap-gutter-sm min-w-0">
            <span class="material-symbols-outlined text-[18px] text-light-on-surface-variant shrink-0" aria-hidden="true">folder</span>
            <span class="font-body text-body-md text-light-on-surface break-all" data-design-text-token="body-md">${folder}</span>
          </div>
          <button
            type="button"
            data-on-click="removeExcludedFolder(${index})"
            class="px-2.5 py-1 rounded text-red-700 hover:bg-red-50 font-label text-label-sm shrink-0 transition-colors duration-state-change"
          >
            Remove
          </button>
        </div>
      `).join('');
    }

    function addExcludedFolder() {
      const nextFolder = sampleFoldersToAdd[sampleIndex % sampleFoldersToAdd.length];
      sampleIndex++;
      if (!customExcludedFolders.includes(nextFolder)) {
        customExcludedFolders.push(nextFolder);
        renderCustomFolders();
        showToast(`Added ${nextFolder} to excluded folders`);
      }
    }

    function removeExcludedFolder(index) {
      const removed = customExcludedFolders.splice(index, 1)[0];
      renderCustomFolders();
      showToast(`Removed ${removed} from excluded folders`);
    }

    function setSwitchState(id, isOn) {
      const btn = document.getElementById(id);
      const knob = btn.querySelector('span');
      btn.setAttribute('aria-checked', String(isOn));
      if (isOn) {
        btn.classList.remove('bg-light-outline-variant');
        btn.classList.add('bg-light-primary');
        knob.classList.remove('translate-x-0', 'bg-light-surface');
        knob.classList.add('translate-x-5', 'bg-light-on-primary');
      } else {
        btn.classList.remove('bg-light-primary');
        btn.classList.add('bg-light-outline-variant');
        knob.classList.remove('translate-x-5', 'bg-light-on-primary');
        knob.classList.add('translate-x-0', 'bg-light-surface');
      }
    }

    function toggleSimpleSwitch(id) {
      const btn = document.getElementById(id);
      const isOn = btn.getAttribute('aria-checked') === 'true';
      setSwitchState(id, !isOn);
    }

    function handleProtectedToggle(id, label) {
      const btn = document.getElementById(id);
      const isOn = btn.getAttribute('aria-checked') === 'true';
      if (isOn) {
        pendingProtectedToggleId = id;
        document.getElementById('admin-dialog-desc').textContent =
          `Disabling "${label}" allows ClearVault to scan critical system or application folders, which may slow down scans and surface sensitive files. Administrator approval is required to continue.`;
        document.getElementById('admin-warning-dialog').classList.remove('hidden');
      } else {
        setSwitchState(id, true);
      }
    }

    function cancelProtectedDisable() {
      pendingProtectedToggleId = null;
      document.getElementById('admin-warning-dialog').classList.add('hidden');
    }

    function confirmProtectedDisable() {
      if (pendingProtectedToggleId) {
        setSwitchState(pendingProtectedToggleId, false);
        pendingProtectedToggleId = null;
      }
      document.getElementById('admin-warning-dialog').classList.add('hidden');
    }

    function toggleDefaultExclusions() {
      const panel = document.getElementById('default-exclusions-panel');
      const icon = document.getElementById('default-exclusions-icon');
      const btn = document.getElementById('default-exclusions-btn');
      const isHidden = panel.classList.contains('hidden');
      panel.classList.toggle('hidden');
      icon.textContent = isHidden ? 'expand_less' : 'expand_more';
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function selectPerformance(level) {
      document.querySelectorAll('.perf-card').forEach((card) => {
        const selected = card.getAttribute('data-perf') === level;
        card.setAttribute('aria-checked', String(selected));
        const radio = card.querySelector('.perf-radio');
        if (selected) {
          card.classList.remove('border', 'border-light-outline-variant', 'bg-light-surface', 'hover:bg-light-surface-container-low');
          card.classList.add('border-2', 'border-light-primary', 'bg-light-surface-variant/40');
          radio.classList.remove('border-light-outline');
          radio.classList.add('border-light-primary');
          radio.innerHTML = '<span class="w-2.5 h-2.5 rounded-full bg-light-primary"></span>';
        } else {
          card.classList.remove('border-2', 'border-light-primary', 'bg-light-surface-variant/40');
          card.classList.add('border', 'border-light-outline-variant', 'bg-light-surface', 'hover:bg-light-surface-container-low');
          radio.classList.remove('border-light-primary');
          radio.classList.add('border-light-outline');
          radio.innerHTML = '';
        }
      });
    }

    function selectTheme(theme) {
      document.querySelectorAll('.theme-card').forEach((card) => {
        const selected = card.getAttribute('data-theme') === theme;
        card.setAttribute('aria-checked', String(selected));
        const radio = card.querySelector('.theme-radio');
        if (selected) {
          card.classList.remove('border', 'border-light-outline-variant', 'bg-light-surface', 'hover:bg-light-surface-container-low');
          card.classList.add('border-2', 'border-light-primary', 'bg-light-surface-variant/40');
          radio.classList.remove('border-light-outline');
          radio.classList.add('border-light-primary');
          radio.innerHTML = '<span class="w-2.5 h-2.5 rounded-full bg-light-primary"></span>';
        } else {
          card.classList.remove('border-2', 'border-light-primary', 'bg-light-surface-variant/40');
          card.classList.add('border', 'border-light-outline-variant', 'bg-light-surface', 'hover:bg-light-surface-container-low');
          radio.classList.remove('border-light-primary');
          radio.classList.add('border-light-outline');
          radio.innerHTML = '';
        }
      });
    }

    function switchSettingsTab(tabId, el) {
      document.querySelectorAll('.settings-panel').forEach((panel) => {
        panel.classList.add('hidden');
      });
      const activePanel = document.getElementById(tabId);
      if (activePanel) activePanel.classList.remove('hidden');

      document.querySelectorAll('.settings-nav-item').forEach((item) => {
        item.classList.remove('bg-light-surface-variant', 'text-light-primary', 'font-label', 'text-label-sm');
        item.classList.add('text-light-on-surface', 'hover:bg-light-surface-container', 'font-body', 'text-body-sm');
      });
      el.classList.remove('text-light-on-surface', 'hover:bg-light-surface-container', 'font-body', 'text-body-sm');
      el.classList.add('bg-light-surface-variant', 'text-light-primary', 'font-label', 'text-label-sm');
    }

    function openRestoreDialog() {
      document.getElementById('restore-dialog').classList.remove('hidden');
    }

    function closeRestoreDialog() {
      document.getElementById('restore-dialog').classList.add('hidden');
    }

    function confirmRestoreDefaults() {
      setSwitchState('toggle-system', true);
      setSwitchState('toggle-apps', true);
      setSwitchState('toggle-recycle', true);
      setSwitchState('toggle-cloud', true);
      setSwitchState('toggle-diagnostics', false);
      setSwitchState('toggle-allow-delete', true);
      selectPerformance('balanced');
      selectTheme('light');
      customExcludedFolders = [];
      renderCustomFolders();
      closeRestoreDialog();
      showToast('All settings restored to recommended defaults');
    }

    function saveSettings() {
      showToast('Settings saved');
    }

    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function showToast(message) {
      const toast = document.getElementById('settings-toast');
      document.getElementById('settings-toast-msg').textContent = message;
      toast.classList.remove('hidden');
      clearTimeout(window._toastTimer);
      window._toastTimer = setTimeout(() => toast.classList.add('hidden'), 3200);
    }

    renderCustomFolders();
  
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
        const menu = document.getElementById('app-menu-dropdown');
        const btn = document.getElementById('app-menu-btn');
        if (menu && btn && !menu.classList.contains('hidden')) {
          menu.classList.add('hidden');
          btn.setAttribute('aria-expanded', 'false');
        }
      }
    });
  