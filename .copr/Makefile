# Source package for COPR (package source type "SCM", method "make srpm").
# COPR runs: make -f .copr/Makefile srpm outdir=<folder> spec=<spec>
.PHONY: srpm
srpm:
	dnf -y install git cargo rust-srpm-macros rpm-build findutils
	git config --global --add safe.directory '*'
	./packaging/build-rpm.sh --source
	cp target/rpm/SRPMS/*.src.rpm "$(outdir)"
