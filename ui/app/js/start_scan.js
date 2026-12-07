
    const sampleFolders = [
      { name: 'Tax_Archive', path: 'Z:\\Tax_Archive\\ITR_2025' },
      { name: 'Tally_Backups', path: 'D:\\Client_Audits\\Tally_Backups' },
      { name: 'GSTR-2B', path: 'E:\\GST_Returns\\GSTR-2B' }
    ];
    let folderIdx = 0;

    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function updateDriveCardStyle(cb) {
      const card = cb.closest('.drive-card');
      if (cb.checked) {
        card.classList.remove('border', 'border-light-outline-variant');
        card.classList.add('border-2', 'border-light-primary');
      } else {
        card.classList.remove('border-2', 'border-light-primary');
        card.classList.add('border', 'border-light-outline-variant');
      }
    }

    function updateSummary() {
      const selectedDrives = Array.from(document.querySelectorAll('.drive-checkbox:checked')).map((cb) => cb.dataset.drive);
      const folderItems = Array.from(document.querySelectorAll('.custom-folder-item'));
      let uniqueFolderCount = 0;

      folderItems.forEach((item) => {
        const path = item.dataset.path || '';
        const drivePrefix = path.slice(0, 2).toUpperCase();
        const badge = item.querySelector('.overlap-badge');
        if (selectedDrives.includes(drivePrefix)) {
          badge.textContent = `Included in ${drivePrefix}`;
          badge.classList.remove('hidden');
        } else {
          badge.classList.add('hidden');
          uniqueFolderCount++;
        }
      });

      const totalLocations = selectedDrives.length + uniqueFolderCount;
      const totalEl = document.getElementById('selection-total');
      const breakdownEl = document.getElementById('selection-breakdown');
      const startBtn = document.getElementById('start-scan-btn');
      const emptyMsg = document.getElementById('no-custom-folders');

      emptyMsg.classList.toggle('hidden', folderItems.length > 0);

      if (totalLocations === 0) {
        totalEl.textContent = '0 locations selected';
        breakdownEl.textContent = 'Select at least one drive or folder to start scanning';
        startBtn.classList.add('opacity-50', 'pointer-events-none');
        startBtn.setAttribute('aria-disabled', 'true');
      } else {
        totalEl.textContent = `${totalLocations} location${totalLocations === 1 ? '' : 's'} selected`;
        breakdownEl.textContent = `${selectedDrives.length} drive${selectedDrives.length === 1 ? '' : 's'} • ${folderItems.length} additional folder${folderItems.length === 1 ? '' : 's'}`;
        startBtn.classList.remove('opacity-50', 'pointer-events-none');
        startBtn.removeAttribute('aria-disabled');
      }
    }

    function selectAllDrives(checked) {
      document.querySelectorAll('.drive-checkbox').forEach((cb) => {
        cb.checked = checked;
        updateDriveCardStyle(cb);
      });
      updateSummary();
    }

    function removeCustomFolder(btn) {
      btn.closest('.custom-folder-item').remove();
      updateSummary();
    }

    function browseAndAddFolder() {
      const folder = sampleFolders[folderIdx % sampleFolders.length];
      folderIdx++;
      const list = document.getElementById('custom-folders-list');
      const row = document.createElement('div');
      row.className = 'custom-folder-item min-h-14 flex items-center justify-between gap-gutter-md px-gutter-md py-3 rounded bg-light-surface border border-light-outline-variant';
      row.dataset.name = folder.name;
      row.dataset.path = folder.path;
      row.innerHTML = `
        <div class="flex items-center gap-gutter-sm flex-1 min-w-0">
          <span class="material-symbols-outlined text-[22px] text-light-primary shrink-0" aria-hidden="true">folder</span>
          <div class="flex flex-col min-w-0 flex-1">
            <span class="font-label text-label-lg text-light-on-surface truncate" data-design-text-token="label-lg">${folder.name}</span>
            <span class="font-mono text-mono-sm text-light-on-surface-variant truncate" title="${folder.path}" data-design-text-token="mono-sm">${folder.path}</span>
          </div>
        </div>
        <div class="flex items-center gap-gutter-sm shrink-0">
          <span class="overlap-badge hidden px-2.5 py-0.5 rounded bg-light-surface-variant text-light-primary font-label text-label-sm whitespace-nowrap" data-design-text-token="label-sm">Covered by drive</span>
          <button type="button" data-on-click="removeCustomFolder(this)" aria-label="Remove ${folder.name}" class="w-8 h-8 rounded-sm flex items-center justify-center text-light-on-surface hover:bg-light-error-container hover:text-light-error transition-colors duration-state-change">
            <span class="material-symbols-outlined text-[18px]" aria-hidden="true">close</span>
          </button>
        </div>
      `;
      list.appendChild(row);
      updateSummary();
    }

    document.querySelectorAll('.drive-checkbox').forEach((cb) => {
      cb.addEventListener('change', () => {
        updateDriveCardStyle(cb);
        updateSummary();
      });
    });

    updateSummary();
  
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
  