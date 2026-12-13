import 'dart:convert';

import 'package:http/http.dart' as http;

// Match a GitHub pull request link and read the owner, repo, and number.
Map<String, dynamic>? parsePrUrl(String url) {
  final match = RegExp(
    r'^https?://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)/pull/(\d+)(?:/.*)?$',
  ).firstMatch(url);

  if (match == null) {
    return null;
  }

  return {
    'owner': match.group(1),
    'repo': match.group(2),
    'number': match.group(3),
  };
}

// Fetch one public pull request and print a simple result.
Future<void> fetchPullRequest(String url) async {
  final pr = parsePrUrl(url);
  if (pr == null) {
    print('Invalid pull request URL');
    return;
  }

  final apiUrl =
      'https://api.github.com/repos/${pr['owner']}/${pr['repo']}/pulls/${pr['number']}';
  final response = await http.get(
    Uri.parse(apiUrl),
    headers: {
      'User-Agent': 'DiffWalk/1.0',
      'X-GitHub-Api-Version': '2022-11-28',
    },
  );

  print(response.statusCode);
  if (response.statusCode != 200) {
    print('Request failed');
    return;
  }

  final json = jsonDecode(response.body);
  print('Request OK');
  print('Title: ${json['title']}');
  print('Base SHA: ${json['base']['sha']}');
  print('Head SHA: ${json['head']['sha']}');
}

Future<void> main() async {
  await fetchPullRequest(
    'https://github.com/flutter/flutter/pull/135578',
  );
}
