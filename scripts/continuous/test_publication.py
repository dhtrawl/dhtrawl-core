"""Exercise real local Git pushes and archive transfer with an offline SSH fixture."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import collector
import runner


class PublicationTest(unittest.TestCase):
    def test_compression_threshold_and_round_trip(self):
        import gzip
        sample = {"windows": list(range(80))}
        raw, zipped = collector.snapshot_payload(sample, 1000)
        self.assertFalse(zipped)
        packed, zipped = collector.snapshot_payload(sample, len(raw)-1)
        self.assertTrue(zipped)
        self.assertEqual(gzip.decompress(packed), raw)
        self.assertEqual(collector.snapshot_payload(sample, len(raw)-1)[0], packed)

    def test_backup_publish_and_retry(self):
        with tempfile.TemporaryDirectory() as tmp:
            base=Path(tmp)
            name="20270102T000000Z-01234567"
            remote=base/"remote";folder=remote/name;folder.mkdir(parents=True)
            result=dict(id=name,started="2027-01-02T00:00:00Z",finished="2027-01-02T00:02:00Z",
                        status="complete",phase="qualification",plan="fixture",duration=120,commit="test",
                        profile="baseline",summary={"unique_torrents_per_sec":2.1},windows=[])
            (folder/"stderr.log").write_text("private fixture")
            runner.seal(folder,result)
            fake=base/"ssh"
            fake.write_text('#!/bin/sh\nfor arg;do last="$arg";done\nexec sh -c "$last"\n')
            fake.chmod(0o700)
            cfg=dict(backup=str(base/"backup"),port=22,host="fixture")
            def git(args,repo):
                subprocess.run(["git",*args],cwd=repo,check=True,capture_output=True)
            for repo in ["page","core"]:
                origin=base/(repo+".git");clone=base/repo
                git(["init","--bare","-b","main",str(origin)],base)
                git(["clone",str(origin),str(clone)],base)
                (clone/"docs").mkdir()
                if repo=="core":
                    for stem in ["benchmark","optimization-history"]:
                        for ext in [".md",".en.md"]:(clone/"docs"/(stem+ext)).write_text("# Sample\n")
                (clone/"README.md").write_text("offline")
                git(["add","."],clone)
                git(["-c","user.name=test","-c","user.email=test@localhost","commit","-m","fixture"],clone)
                git(["push","origin","HEAD:main"],clone)
                cfg[repo+"_clone"]=str(clone)
            Path(cfg["backup"]).mkdir()
            with patch.object(collector,"REMOTE",str(remote)),patch.dict(os.environ,PATH=str(base)+":"+os.environ["PATH"]):
                collector.collect_connected(cfg,["ssh","fixture"],Path(cfg["backup"]))
                collector.collect_connected(cfg,["ssh","fixture"],Path(cfg["backup"]))
            self.assertTrue((base/"backup"/name/"stderr.log.gz").exists())
            self.assertTrue((folder/"backed-up").exists())
            self.assertFalse((folder/"stderr.log.gz").exists())
            self.assertEqual((base/"core/docs/benchmark.md").read_text().count(name),2)
            self.assertEqual(list(json.loads((base/"page/public/continuous/index.json").read_text())),[name])
            self.assertFalse(list((base/"page").rglob("stderr.log.gz")))
