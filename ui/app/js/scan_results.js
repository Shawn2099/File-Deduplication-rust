
    const DUPLICATE_GROUPS = [
      {
        id: 'grp-1',
        filename: 'Tally_Data_FY25_Backup.zip',
        ext: 'zip',
        icon: 'folder_zip',
        iconColor: 'text-light-primary',
        sizeMB: 428.5,
        sizeLabel: '428.5 MB per copy',
        expanded: true,
        paths: [
          'D:\\Client_Audits\\FY2025-26\\Tally_Backups\\Mehta_Grp\\Tally_Data_FY25_Backup.zip',
          'E:\\GST_Backups\\Tally_Archives\\2025\\Tally_Data_FY25_Backup.zip',
          'Z:\\Firm_Archive\\Client_Backups\\Mehta_Grp\\Tally_Data_FY25_Backup.zip',
          'D:\\Old_Records\\FY25_Temp\\Tally_Data_FY25_Backup.zip'
        ]
      },
      {
        id: 'grp-2',
        filename: 'Audit_Report_2025.pdf',
        ext: 'pdf',
        icon: 'picture_as_pdf',
        iconColor: 'text-light-error',
        sizeMB: 28.6,
        sizeLabel: '28.6 MB per copy',
        expanded: true,
        paths: [
          'D:\\Client_Audits\\FY2025-26\\Reports\\Audit_Report_2025.pdf',
          'E:\\GST_Backups\\Reports\\Audit_Report_2025.pdf',
          'Z:\\Firm_Archive\\2025\\Audit_Report_2025.pdf',
          'D:\\Old_Records\\Audit_Report_2025.pdf'
        ]
      },
      {
        id: 'grp-3',
        filename: 'GSTR2B_Nov2025_MehtaLLP.xlsx',
        ext: 'xlsx',
        icon: 'table_view',
        iconColor: 'text-light-secondary',
        sizeMB: 14.2,
        sizeLabel: '14.2 MB per copy',
        expanded: true,
        paths: [
          'D:\\Client_Audits\\FY2025-26\\GST_Exports\\GSTR2B_Nov2025_MehtaLLP.xlsx',
          'E:\\GST_Backups\\Monthly_Returns\\Nov2025\\GSTR2B_Nov2025_MehtaLLP.xlsx',
          'Z:\\Firm_Archive\\GST_Filings\\MehtaLLP\\GSTR2B_Nov2025_MehtaLLP.xlsx'
        ]
      },
      {
        id: 'grp-4',
        filename: 'KYC_PAN_Directors_Scan.pdf',
        ext: 'pdf',
        icon: 'picture_as_pdf',
        iconColor: 'text-light-error',
        sizeMB: 52.1,
        sizeLabel: '52.1 MB per copy',
        expanded: true,
        paths: [
          'D:\\Client_Audits\\FY2025-26\\KYC_Records\\KYC_PAN_Directors_Scan.pdf',
          'E:\\Compliance_Vault\\Director_KYC\\KYC_PAN_Directors_Scan.pdf',
          'Z:\\Firm_Archive\\Onboarding\\KYC_PAN_Directors_Scan.pdf',
          'D:\\Shared_Scans\\2025\\KYC_PAN_Directors_Scan.pdf',
          'E:\\Pending_Review\\KYC_PAN_Directors_Scan.pdf'
        ]
      },
      {
        id: 'grp-5',
        filename: 'BalanceSheet_Final_v3.xlsx',
        ext: 'xlsx',
        icon: 'table_view',
        iconColor: 'text-light-secondary',
        sizeMB: 6.4,
        sizeLabel: '6.4 MB per copy',
        expanded: true,
        paths: [
          'D:\\Client_Audits\\FY2025-26\\Working_Papers\\BalanceSheet_Final_v3.xlsx',
          'Z:\\Firm_Archive\\Financial_Statements\\BalanceSheet_Final_v3.xlsx'
        ]
      }
    ];

    let selectedPathKey = null;
    let contextTargetPath = '';

    function renderGroups() {
      const query = document.getElementById('search-input').value.trim().toLowerCase();
      const typeFilter = document.getElementById('filter-type').value;
      const locFilter = document.getElementById('filter-location').value;
      const modifiedFilter = document.getElementById('filter-modified').value;
      const sortBy = document.getElementById('sort-select').value;

      let filtered = DUPLICATE_GROUPS.filter((g) => {
        if (typeFilter !== 'all' && g.ext !== typeFilter) return false;
        if (locFilter !== 'all' && !g.paths.some((p) => p.startsWith(locFilter))) return false;
        if (query) {
          const matchName = g.filename.toLowerCase().includes(query);
          const matchExt = g.ext.toLowerCase().includes(query);
          const matchPath = g.paths.some((p) => p.toLowerCase().includes(query));
          if (!matchName && !matchExt && !matchPath) return false;
        }
        return true;
      });

      filtered.sort((a, b) => {
        if (sortBy === 'size_desc') return b.sizeMB - a.sizeMB;
        if (sortBy === 'copies_desc') return b.paths.length - a.paths.length;
        return a.filename.localeCompare(b.filename);
      });

      const container = document.getElementById('groups-container');
      const rangeEl = document.getElementById('results-range');

      if (filtered.length === 0) {
        rangeEl.textContent = 'Showing 0 of 412 groups';
        container.innerHTML = `
          <div class="p-gutter-xl text-center flex flex-col items-center gap-gutter-sm">
            <span class="material-symbols-outlined text-[32px] text-light-outline" aria-hidden="true">search_off</span>
            <p class="font-title text-title-md text-light-on-surface">No matching duplicate groups</p>
            <p class="font-body text-body-md text-light-on-surface-variant">Try clearing your search or adjusting the filters above.</p>
          </div>
        `;
        return;
      }

      const isUnfiltered = !query && typeFilter === 'all' && locFilter === 'all' && modifiedFilter === 'all';
      rangeEl.textContent = isUnfiltered
        ? 'Showing 1–50 of 412 groups'
        : `Showing 1–${filtered.length} of ${filtered.length} matching groups`;

      container.innerHTML = filtered.map((group) => {
        const chevronIcon = group.expanded ? 'expand_more' : 'chevron_right';
        const rowsHtml = group.expanded ? `
          <div class="divide-y divide-light-outline-variant border-t border-light-outline-variant bg-light-surface">
            ${group.paths.map((filePath, idx) => {
              const rowKey = `${group.id}-${idx}`;
              const isSelected = selectedPathKey === rowKey;
              const rowBg = isSelected ? 'bg-light-surface-variant border-l-4 border-l-light-primary' : 'hover:bg-light-surface-container-low';
              const escapedPath = filePath.replace(/\\/g, '\\\\').replace(/'/g, "\\'");
              const wrappablePath = filePath.replace(/\\/g, '\\<wbr>');
              return `
                <div
                  role="button"
                  tabindex="0"
                  title="Double-click to open this file in Windows Explorer"
                  data-on-click="selectPathRow('${rowKey}')"
                  data-on-dblclick="locateInExplorer('${escapedPath}')"
                  data-on-contextmenu="openPathContextMenu(event, '${escapedPath}')"
                  class="group pl-12 pr-gutter-lg py-3 flex items-start gap-gutter-sm cursor-pointer select-text transition-colors duration-state-change ${rowBg}"
                >
                  <span class="material-symbols-outlined text-[18px] text-light-primary mt-0.5 shrink-0" aria-hidden="true">folder</span>
                  <span class="font-body text-body-md text-light-primary group-hover:underline leading-relaxed [overflow-wrap:anywhere] min-w-0 flex-1" data-design-text-token="body-md">${wrappablePath}</span>
                </div>
              `;
            }).join('')}
          </div>
        ` : '';

        return `
          <div>
            <button
              type="button"
              data-on-click="toggleGroup('${group.id}')"
              aria-expanded="${group.expanded}"
              class="w-full px-gutter-lg py-3.5 bg-light-surface-container hover:bg-light-surface-variant flex flex-wrap items-center justify-between gap-gutter-md text-left transition-colors duration-state-change"
            >
              <div class="flex items-center gap-gutter-sm min-w-0">
                <span class="material-symbols-outlined text-[20px] text-light-on-surface-variant shrink-0" aria-hidden="true">${chevronIcon}</span>
                <span class="material-symbols-outlined text-[22px] ${group.iconColor} shrink-0" aria-hidden="true">${group.icon}</span>
                <span class="font-title text-title-md text-light-on-surface break-all" data-design-text-token="title-md">${group.filename}</span>
              </div>

              <div class="flex items-center gap-gutter-md shrink-0">
                <span class="inline-flex items-center px-3 py-1 rounded-full bg-light-surface-variant text-light-primary font-label text-label-sm tabular-nums whitespace-nowrap" data-design-text-token="label-sm">
                  ${group.paths.length} copies found
                </span>
                <span class="font-body text-body-md text-light-on-surface-variant tabular-nums whitespace-nowrap" data-design-text-token="body-md">
                  ${group.sizeLabel}
                </span>
              </div>
            </button>
            ${rowsHtml}
          </div>
        `;
      }).join('');
    }

    function toggleGroup(groupId) {
      const grp = DUPLICATE_GROUPS.find((g) => g.id === groupId);
      if (grp) {
        grp.expanded = !grp.expanded;
        renderGroups();
      }
    }

    function toggleAllGroups(expand) {
      DUPLICATE_GROUPS.forEach((g) => { g.expanded = expand; });
      renderGroups();
    }

    function applyFilters() {
      renderGroups();
    }

    function resetFilters() {
      document.getElementById('search-input').value = '';
      document.getElementById('filter-type').value = 'all';
      document.getElementById('filter-location').value = 'all';
      document.getElementById('filter-modified').value = 'all';
      renderGroups();
    }

    function selectPathRow(rowKey) {
      selectedPathKey = rowKey;
      renderGroups();
    }

    function locateInExplorer(filePath) {
      showToast(`Opening Windows Explorer: ${filePath}`);
    }

    function openPathContextMenu(event, filePath) {
      event.preventDefault();
      contextTargetPath = filePath;
      const menu = document.getElementById('path-context-menu');
      menu.style.left = `${Math.min(event.clientX, window.innerWidth - 240)}px`;
      menu.style.top = `${Math.min(event.clientY, window.innerHeight - 160)}px`;
      menu.classList.remove('hidden');
    }

    function handleContextAction(action) {
      document.getElementById('path-context-menu').classList.add('hidden');
      if (action === 'open-file') {
        showToast(`Opening file: ${contextTargetPath}`);
      } else if (action === 'open-folder') {
        showToast(`Opening containing folder for: ${contextTargetPath}`);
      } else if (action === 'copy-path') {
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(contextTargetPath).catch(() => {});
        }
        showToast('Full path copied to clipboard');
      }
    }

    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function toggleReportMenu() {
      const menu = document.getElementById('report-menu');
      const btn = document.getElementById('create-report-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function exportReport(format) {
      document.getElementById('report-menu').classList.add('hidden');
      document.getElementById('create-report-btn').setAttribute('aria-expanded', 'false');
      showToast(`${format} report generated with all 412 duplicate groups and file paths.`);
    }

    function showToast(message) {
      const toast = document.getElementById('results-toast');
      document.getElementById('results-toast-msg').textContent = message;
      toast.classList.remove('hidden');
      clearTimeout(window._toastTimer);
      window._toastTimer = setTimeout(() => toast.classList.add('hidden'), 3500);
    }

    document.addEventListener('click', (e) => {
      const ctx = document.getElementById('path-context-menu');
      if (!ctx.classList.contains('hidden') && !ctx.contains(e.target)) {
        ctx.classList.add('hidden');
      }
      const rpt = document.getElementById('report-menu');
      const rptBtn = document.getElementById('create-report-btn');
      if (!rpt.classList.contains('hidden') && !rpt.contains(e.target) && !rptBtn.contains(e.target)) {
        rpt.classList.add('hidden');
        rptBtn.setAttribute('aria-expanded', 'false');
      }
    });

    renderGroups();
  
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
        closeNewScanModal();
        const menu = document.getElementById('app-menu-dropdown');
        const btn = document.getElementById('app-menu-btn');
        if (menu && btn && !menu.classList.contains('hidden')) {
          menu.classList.add('hidden');
          btn.setAttribute('aria-expanded', 'false');
        }
      }
    });

    function openNewScanModal() {
      document.getElementById('new-scan-modal').classList.remove('hidden');
    }

    function closeNewScanModal() {
      const el = document.getElementById('new-scan-modal');
      if (el) el.classList.add('hidden');
    }
  